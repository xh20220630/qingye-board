#define NOMINMAX
#include <windows.h>
#include <wrl/client.h>
#include <d3d11_4.h>
#include <dxgi1_3.h>
#include <mfapi.h>
#include <mfidl.h>
#include <mferror.h>
#include <mftransform.h>
#include <codecapi.h>
#include <wmcodecdsp.h>
#include <algorithm>
#include <memory>
#include <new>

using Microsoft::WRL::ComPtr;
#define CHECK(call) do { const HRESULT hr_ = (call); if (FAILED(hr_)) return hr_; } while (false)

#include <qingye/upscale.h>

namespace {
// 只读已完成的 GPU 时间戳，不等待渲染线程或提交额外的 Flush。
struct GpuMeter {
    struct Slot {
        ComPtr<ID3D11Query> clock, start, end;
        bool pending = false;
        UINT generation = 0;
    };
    Slot slots[4];
    bool enabled = false, fast = false;
    UINT us = 0, samples = 0, generation = 0, slow = 0, cool = 0;

    void init(ID3D11Device* device) {
        D3D11_QUERY_DESC disjoint{D3D11_QUERY_TIMESTAMP_DISJOINT,0};
        D3D11_QUERY_DESC stamp{D3D11_QUERY_TIMESTAMP,0};
        for (auto& s : slots) {
            if (FAILED(device->CreateQuery(&disjoint,&s.clock)) ||
                FAILED(device->CreateQuery(&stamp,&s.start)) ||
                FAILED(device->CreateQuery(&stamp,&s.end))) return;
        }
        enabled = true;
    }

    void reset() {
        ++generation;
        fast = false;
        us = samples = slow = cool = 0;
    }

    void record(UINT elapsed, bool adaptive) {
        us = us ? (us * 3 + elapsed + 2) / 4 : elapsed;
        if (!adaptive) return;
        // 给解码、色彩转换与提交留出余量。降负载要连续超时，恢复质量使用更长的观察期。
        slow = !fast && elapsed > 5600 ? slow + 1 : 0;
        cool = fast && us < 2200 ? cool + 1 : 0;
        if (slow >= 3 || cool >= 60) {
            fast = !fast;
            ++generation;
            slow = cool = 0;
        }
    }

    Slot* begin(ID3D11DeviceContext* ctx, bool adaptive) {
        if (!enabled) return nullptr;
        Slot* freeSlot = nullptr;
        constexpr UINT flags = D3D11_ASYNC_GETDATA_DONOTFLUSH;
        for (auto& s : slots) {
            if (s.pending) {
                D3D11_QUERY_DATA_TIMESTAMP_DISJOINT clock{};
                UINT64 a=0, b=0;
                if (ctx->GetData(s.clock.Get(),&clock,sizeof(clock),flags) != S_OK ||
                    ctx->GetData(s.start.Get(),&a,sizeof(a),flags) != S_OK ||
                    ctx->GetData(s.end.Get(),&b,sizeof(b),flags) != S_OK) continue;
                s.pending = false;
                if (generation == s.generation && !clock.Disjoint && clock.Frequency && b > a) {
                    const double cost = double(b - a) * 1e6 / double(clock.Frequency);
                    if (cost < 1000000.) record(UINT(cost+.5),adaptive);
                }
            }
            if (!freeSlot) freeSlot = &s;
        }
        if (samples++ % 6 != 0 || !freeSlot) return nullptr;
        freeSlot->generation = generation;
        ctx->Begin(freeSlot->clock.Get());
        ctx->End(freeSlot->start.Get());
        return freeSlot;
    }

    void end(ID3D11DeviceContext* ctx, Slot* slot) {
        if (!slot) return;
        ctx->End(slot->end.Get());
        ctx->End(slot->clock.Get());
        slot->pending = true;
    }
};

struct Player {
    HWND window;
    UINT width = 0, height = 0;
    bool com = false, mf = false;
    ComPtr<ID3D11Device> device;
    ComPtr<ID3D11DeviceContext> context;
    ComPtr<IMFDXGIDeviceManager> manager;
    ComPtr<IMFTransform> decoder;
    ComPtr<IMFSample> lastFrame;
    ComPtr<ID3D11VideoContext> video;
    ComPtr<ID3D11VideoDevice> videoDevice;
    ComPtr<ID3D11VideoProcessorEnumerator> formats;
    ComPtr<ID3D11VideoProcessor> processor;
    ComPtr<IDXGISwapChain2> chain;
    ComPtr<ID3D11VideoProcessorOutputView> output;
    struct Input {
        ID3D11Texture2D* texture = nullptr;
        UINT slice = 0;
        ComPtr<ID3D11VideoProcessorInputView> view;
    };
    Input inputs[16];
    UINT nextInput = 0;
    GpuMeter meter;
    qingye::Upscaler scaler;
    qingye::Plan layout{};
    bool ready = false, enhanced = false;
    bool retryPresent = false;
    unsigned options = 1, applied = 0;
    UINT backWidth = 0, backHeight = 0;

    explicit Player(HWND hwnd) : window(hwnd) {}

    void resetInputs() {
        for (auto& input : inputs) input = {};
        nextInput = 0;
    }

    void releaseFormat() {
        resetInputs();
        meter.reset();
        retryPresent = false;
        lastFrame.Reset();
        if (decoder) decoder->ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0);
        decoder.Reset();
        scaler.unbind();
        scaler.native.Reset();
        output.Reset();
        processor.Reset();
        formats.Reset();
    }

    ~Player() {
        releaseFormat();
        chain.Reset();
        scaler = qingye::Upscaler{};
        video.Reset();
        videoDevice.Reset();
        manager.Reset();
        if (context) {
            context->ClearState();
            context->Flush();
        }
        context.Reset();
        device.Reset();
        if (mf) MFShutdown();
        if (com) CoUninitialize();
    }

    HRESULT selectOutput() {
        resetInputs();
        for (DWORD i = 0; ; ++i) {
            ComPtr<IMFMediaType> type;
            CHECK(decoder->GetOutputAvailableType(0, i, &type));
            GUID sub;
            CHECK(type->GetGUID(MF_MT_SUBTYPE, &sub));
            if (sub != MFVideoFormat_NV12) continue;
            CHECK(decoder->SetOutputType(0, type.Get(), 0));
            MFT_OUTPUT_STREAM_INFO info{};
            CHECK(decoder->GetOutputStreamInfo(0, &info));
            return (info.dwFlags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES) ? S_OK : MF_E_UNSUPPORTED_D3D_TYPE;
        }
    }

    HRESULT init() {
        CHECK(CoInitializeEx(nullptr, COINIT_MULTITHREADED));
        com = true;
        CHECK(MFStartup(MF_VERSION));
        mf = true;
        CHECK(D3D11CreateDevice(nullptr, D3D_DRIVER_TYPE_HARDWARE, nullptr,
            D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            nullptr, 0, D3D11_SDK_VERSION, &device, nullptr, &context));
        ComPtr<ID3D11Multithread> threads;
        CHECK(context.As(&threads));
        threads->SetMultithreadProtected(TRUE);
        UINT token;
        CHECK(MFCreateDXGIDeviceManager(&token, &manager));
        CHECK(manager->ResetDevice(device.Get(), token));
        CHECK(device.As(&videoDevice));
        CHECK(context.As(&video));
        ready = SUCCEEDED(scaler.init(device.Get(), true));
        if (ready) meter.init(device.Get());
        return S_OK;
    }

    HRESULT configure(UINT w, UINT h, UINT fps) {
        // 旋转只重建与码流相关的资源，保留同一窗口的交换链和 GPU 设备。
        releaseFormat();
        width = w;
        height = h;
        CHECK(CoCreateInstance(CLSID_CMSH264DecoderMFT, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&decoder)));
        ComPtr<ICodecAPI> codec;
        CHECK(decoder.As(&codec));
        VARIANT low{};
        low.vt = VT_UI4;
        low.ulVal = 1;
        CHECK(codec->SetValue(&CODECAPI_AVLowLatencyMode, &low));
        CHECK(decoder->ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, (ULONG_PTR)manager.Get()));
        ComPtr<IMFMediaType> type;
        CHECK(MFCreateMediaType(&type));
        CHECK(type->SetGUID(MF_MT_MAJOR_TYPE, MFMediaType_Video));
        CHECK(type->SetGUID(MF_MT_SUBTYPE, MFVideoFormat_H264));
        CHECK(MFSetAttributeSize(type.Get(), MF_MT_FRAME_SIZE, width, height));
        CHECK(MFSetAttributeRatio(type.Get(), MF_MT_FRAME_RATE, fps, 1));
        CHECK(MFSetAttributeRatio(type.Get(), MF_MT_PIXEL_ASPECT_RATIO, 1, 1));
        CHECK(type->SetUINT32(MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive));
        CHECK(decoder->SetInputType(0, type.Get(), 0));
        CHECK(selectOutput());
        CHECK(decoder->ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0));
        CHECK(decoder->ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0));
        D3D11_VIDEO_PROCESSOR_CONTENT_DESC desc{};
        desc.InputFrameFormat = D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE;
        desc.InputWidth = desc.OutputWidth = width;
        desc.InputHeight = desc.OutputHeight = height;
        desc.InputFrameRate = desc.OutputFrameRate = {fps, 1};
        desc.Usage = D3D11_VIDEO_USAGE_PLAYBACK_NORMAL;
        CHECK(videoDevice->CreateVideoProcessorEnumerator(&desc, &formats));
        CHECK(videoDevice->CreateVideoProcessor(formats.Get(), 0, &processor));
        D3D11_VIDEO_PROCESSOR_COLOR_SPACE src{}, dst{};
        src.YCbCr_Matrix = width >= 1280 || height >= 1280;
        src.Nominal_Range = D3D11_VIDEO_PROCESSOR_NOMINAL_RANGE_16_235;
        dst.Nominal_Range = D3D11_VIDEO_PROCESSOR_NOMINAL_RANGE_0_255;
        video->VideoProcessorSetStreamColorSpace(processor.Get(), 0, &src);
        video->VideoProcessorSetOutputColorSpace(processor.Get(), &dst);
        video->VideoProcessorSetStreamAutoProcessingMode(processor.Get(), 0, FALSE);
        video->VideoProcessorSetStreamFrameFormat(processor.Get(), 0, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE);
        RECT source{0, 0, (LONG)width, (LONG)height};
        video->VideoProcessorSetStreamSourceRect(processor.Get(), 0, TRUE, &source);
        D3D11_VIDEO_COLOR black{};
        black.RGBA.A = 1;
        video->VideoProcessorSetOutputBackgroundColor(processor.Get(), FALSE, &black);
        return S_OK;
    }

    HRESULT resize(UINT w, UINT h) {
        if (!output || applied != options) meter.reset();
        constexpr UINT flags = DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT;
        output.Reset();
        scaler.unbind();
        if (chain) {
            if (w != backWidth || h != backHeight)
                CHECK(chain->ResizeBuffers(0, w, h, DXGI_FORMAT_UNKNOWN, flags));
        } else {
            ComPtr<IDXGIDevice> dx;
            ComPtr<IDXGIAdapter> adapter;
            ComPtr<IDXGIFactory2> factory;
            CHECK(device.As(&dx));
            CHECK(dx->GetAdapter(&adapter));
            CHECK(adapter->GetParent(IID_PPV_ARGS(&factory)));
            DXGI_SWAP_CHAIN_DESC1 d{};
            d.Width = w;
            d.Height = h;
            d.Format = DXGI_FORMAT_B8G8R8A8_UNORM;
            d.BufferCount = 2;
            d.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT;
            d.SampleDesc.Count = 1;
            d.SwapEffect = DXGI_SWAP_EFFECT_FLIP_DISCARD;
            d.Flags = flags;
            ComPtr<IDXGISwapChain1> created;
            CHECK(factory->CreateSwapChainForHwnd(device.Get(), window, &d, nullptr, nullptr, &created));
            CHECK(created.As(&chain));
            CHECK(chain->SetMaximumFrameLatency(1));
            factory->MakeWindowAssociation(window, DXGI_MWA_NO_ALT_ENTER);
        }
        ComPtr<ID3D11Texture2D> buffer;
        CHECK(chain->GetBuffer(0, IID_PPV_ARGS(&buffer)));
        D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC view{};
        view.ViewDimension = D3D11_VPOV_DIMENSION_TEXTURE2D;
        const auto mode = static_cast<qingye::Mode>(options & 3);
        const bool center = (options & 4) != 0;
        layout = qingye::plan(width,height,w,h,qingye::Mode::Standard,center);
        auto box = layout.viewport;
        RECT dest{box.x, box.y, box.x+box.w, box.y+box.h};
        RECT source{0, 0, LONG(width), LONG(height)};
        enhanced = false;
        if (ready && mode != qingye::Mode::Standard) {
            HRESULT hr = scaler.prepare(device.Get(),buffer.Get(),width,height,mode,center);
            if (SUCCEEDED(hr)) hr = videoDevice->CreateVideoProcessorOutputView(
                scaler.native.Get(), formats.Get(), &view, &output);
            if (SUCCEEDED(hr)) {
                enhanced = true;
                layout = scaler.layout;
                dest = {0, 0, LONG(width), LONG(height)};
            } else {
                scaler.unbind();
                scaler.native.Reset();
            }
        }
        if (!enhanced) {
            scaler.intermediate.Reset();
            scaler.native.Reset();
            auto crop=layout.crop;
            source={crop.x,crop.y,crop.x+crop.w,crop.y+crop.h};
            CHECK(videoDevice->CreateVideoProcessorOutputView(buffer.Get(), formats.Get(), &view, &output));
        }
        video->VideoProcessorSetStreamSourceRect(processor.Get(), 0, TRUE, &source);
        video->VideoProcessorSetStreamDestRect(processor.Get(), 0, TRUE, &dest);
        applied=options;
        backWidth = w;
        backHeight = h;
        return S_OK;
    }

    HRESULT present(bool onlyChanged = false) {
        if (!lastFrame) return S_FALSE;
        RECT area{};
        if (!GetClientRect(window, &area)) return E_HANDLE;
        if (!area.right || !area.bottom) return S_FALSE;
        if ((options & 3) == unsigned(qingye::Mode::Automatic)) {
            MONITORINFO display{};
            display.cbSize = sizeof(display);
            if (GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &display)) {
                const auto& r = display.rcMonitor;
                options = (options & ~3u) | unsigned(qingye::displayMode(r.right - r.left, r.bottom - r.top));
            }
        }
        if (!output || applied != options || UINT(area.right) != backWidth || UINT(area.bottom) != backHeight) {
            CHECK(resize(area.right, area.bottom));
        } else if (onlyChanged && !retryPresent) {
            return S_FALSE;
        }
        ComPtr<IMFMediaBuffer> buffer;
        ComPtr<IMFDXGIBuffer> image;
        ComPtr<ID3D11Texture2D> texture;
        CHECK(lastFrame->GetBufferByIndex(0, &buffer));
        CHECK(buffer.As(&image));
        CHECK(image->GetResource(IID_PPV_ARGS(&texture)));
        D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC in{};
        in.ViewDimension = D3D11_VPIV_DIMENSION_TEXTURE2D;
        CHECK(image->GetSubresourceIndex(&in.Texture2D.ArraySlice));
        // 解码池循环使用同一组纹理。视图持有资源引用，只在当前输出格式内复用。
        ID3D11VideoProcessorInputView* view = nullptr;
        for (auto& cached : inputs) {
            if (cached.texture == texture.Get() && cached.slice == in.Texture2D.ArraySlice) {
                view = cached.view.Get();
                break;
            }
        }
        if (!view) {
            auto& entry = inputs[nextInput++ % _countof(inputs)];
            entry = {};
            CHECK(videoDevice->CreateVideoProcessorInputView(texture.Get(), formats.Get(), &in, &entry.view));
            entry.texture = texture.Get();
            entry.slice = in.Texture2D.ArraySlice;
            view = entry.view.Get();
        }
        D3D11_VIDEO_PROCESSOR_STREAM stream{};
        stream.Enable = TRUE;
        stream.pInputSurface = view;
        CHECK(video->VideoProcessorBlt(processor.Get(), output.Get(), 0, 1, &stream));
        if (enhanced) {
            auto* slot = meter.begin(context.Get(), scaler.realtime != nullptr);
            scaler.draw(context.Get(), meter.fast);
            meter.end(context.Get(), slot);
        }
        HRESULT result = chain->Present(0, DXGI_PRESENT_DO_NOT_WAIT);
        // 滑动刚结束时可能再也没有下一帧，交换链繁忙时保留最后一帧供空闲重绘。
        retryPresent = result == DXGI_ERROR_WAS_STILL_DRAWING;
        return retryPresent ? S_FALSE : result;
    }

    HRESULT push(const BYTE* bytes, DWORD size, LONGLONG time, LONGLONG duration, bool show) {
        ComPtr<IMFMediaBuffer> buffer;
        CHECK(MFCreateMemoryBuffer(size, &buffer));
        BYTE* ptr;
        CHECK(buffer->Lock(&ptr, nullptr, nullptr));
        memcpy(ptr, bytes, size);
        CHECK(buffer->Unlock());
        CHECK(buffer->SetCurrentLength(size));
        ComPtr<IMFSample> frame;
        CHECK(MFCreateSample(&frame));
        CHECK(frame->AddBuffer(buffer.Get()));
        CHECK(frame->SetSampleTime(time));
        CHECK(frame->SetSampleDuration(duration));
        CHECK(decoder->ProcessInput(0, frame.Get(), 0));
        // 保留预测帧的解码依赖，只向交换链提交最新一张已解码的纹理。
        ComPtr<IMFSample> latest;
        for (;;) {
            MFT_OUTPUT_DATA_BUFFER data{};
            DWORD flags = 0;
            HRESULT result = decoder->ProcessOutput(0, 1, &data, &flags);
            if (data.pEvents) data.pEvents->Release();
            ComPtr<IMFSample> current;
            current.Attach(data.pSample);
            if (result == MF_E_TRANSFORM_NEED_MORE_INPUT) break;
            if (result == MF_E_TRANSFORM_STREAM_CHANGE) {
                CHECK(selectOutput());
                continue;
            }
            CHECK(result);
            if (!current) return E_UNEXPECTED;
            latest = current;
        }
        if (!show || !latest) return S_FALSE;
        lastFrame = std::move(latest);
        return present();
    }
};
}

extern "C" HRESULT cast_new(HWND hwnd, void** out) {
    std::unique_ptr<Player> p(new (std::nothrow) Player(hwnd));
    if (!p) return E_OUTOFMEMORY;
    CHECK(p->init());
    *out = p.release();
    return S_OK;
}

extern "C" HRESULT cast_configure(void* ptr, UINT w, UINT h, UINT fps) {
    return static_cast<Player*>(ptr)->configure(w, h, fps);
}

extern "C" HRESULT cast_frame(void* ptr, const BYTE* data, DWORD len, LONGLONG time, LONGLONG duration,
                              int show, unsigned options, UINT* sizes) {
    Player* p = static_cast<Player*>(ptr);
    p->options = options;
    // 静止时复用最后一张解码纹理响应缩放或全屏变化，不重复计入投屏帧率。
    HRESULT result = data ? p->push(data, len, time, duration, show != 0) : p->present(true);
    sizes[0] = p->enhanced ? p->layout.render.w : 0;
    sizes[1] = p->enhanced ? p->layout.render.h : 0;
    sizes[2] = p->layout.viewport.w;
    sizes[3] = p->layout.viewport.h;
    return result;
}

extern "C" UINT cast_gpu_us(void* ptr, UINT* fast) {
    const Player* p = static_cast<Player*>(ptr);
    *fast = p->enhanced && p->meter.fast;
    return p->enhanced ? p->meter.us : 0;
}

extern "C" void cast_close(void* ptr) {
    delete static_cast<Player*>(ptr);
}
