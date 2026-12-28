#define NOMINMAX
#define UNICODE
#define _UNICODE
#include <windows.h>
#include <shlobj.h>
#include <mfapi.h>
#include <mferror.h>
#include <mfidl.h>
#include <mfreadwrite.h>
#include <codecapi.h>
#include <cstdio>
#include <fcntl.h>
#include <io.h>
#include <filesystem>
#include <string>
#include <vector>
#include <qingye/upscale.h>
#include "aac_timing.h"

namespace {
using Microsoft::WRL::ComPtr;
using qingye::Mode;
using qingye::Upscaler;
namespace fs = std::filesystem;
constexpr HRESULT cancelled = HRESULT_FROM_WIN32(ERROR_CANCELLED);
struct Error { HRESULT code; int line; };
void check(HRESULT hr, int line) {
    if (FAILED(hr)) throw Error{hr, line};
}
#define CHECK(call) check((call), __LINE__)

struct Job {
    fs::path input, output;
    Mode mode = Mode::Qhd;
    bool interactive = false;
    const wchar_t* step = L"选择视频";
    ComPtr<IProgressDialog> progress;

    void select(int argc, wchar_t** argv) {
        interactive = argc <= 2;
        if (argc == 1) {
            ComPtr<IFileOpenDialog> dialog;
            CHECK(CoCreateInstance(CLSID_FileOpenDialog, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&dialog)));
            COMDLG_FILTERSPEC types[] = {{L"视频文件", L"*.mp4;*.mov;*.m4v;*.mkv;*.avi;*.wmv"}};
            CHECK(dialog->SetFileTypes(1, types));
            CHECK(dialog->SetTitle(L"青野视频超分  ·  选择要增强的视频"));
            CHECK(dialog->SetOkButtonLabel(L"开始导出"));
            ComPtr<IFileDialogCustomize> settings;
            CHECK(dialog.As(&settings));
            CHECK(settings->StartVisualGroup(10, L"输出画质"));
            CHECK(settings->AddComboBox(11));
            CHECK(settings->AddControlItem(11, 2, L"2K   ·   2560 × 1440"));
            CHECK(settings->AddControlItem(11, 3, L"4K   ·   3840 × 2160"));
            CHECK(settings->SetSelectedControlItem(11, 2));
            CHECK(settings->EndVisualGroup());
            CHECK(settings->AddText(12, L"竖屏自动转为纵向尺寸，另存到原视频所在文件夹。"));
            CHECK(dialog->Show(nullptr));
            DWORD quality = 2;
            CHECK(settings->GetSelectedControlItem(11, &quality));
            mode = quality == 3 ? Mode::Uhd : Mode::Qhd;
            ComPtr<IShellItem> item;
            CHECK(dialog->GetResult(&item));
            PWSTR path = nullptr;
            CHECK(item->GetDisplayName(SIGDN_FILESYSPATH, &path));
            input = path;
            CoTaskMemFree(path);
        } else {
            input = fs::absolute(argv[1]);
            if (argc == 4 && !_wcsicmp(argv[3], L"4k")) mode = Mode::Uhd;
            else if (argc > 4 || (argc == 4 && _wcsicmp(argv[3], L"2k"))) {
                step = L"用法  QingyeVideo.exe input.mp4 output.mp4 [2k|4k]";
                CHECK(E_INVALIDARG);
            }
        }
        if (!fs::is_regular_file(input)) CHECK(HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND));
        if (interactive) {
            const auto stem = input.stem().wstring() + (mode == Mode::Uhd ? L".4K" : L".2K");
            for (int i = 1; ; ++i) {
                auto suffix = i == 1 ? L"" : L" (" + std::to_wstring(i) + L")";
                output = input.parent_path() / (stem + suffix + L".mp4");
                if (!fs::exists(output)) break;
            }
            CHECK(CoCreateInstance(CLSID_ProgressDialog, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&progress)));
            progress->SetTitle(L"青野视频超分");
            progress->SetLine(1, mode == Mode::Uhd ? L"正在增强画面并导出 4K 视频" : L"正在增强画面并导出 2K 视频", FALSE, nullptr);
            progress->SetLine(2, output.filename().c_str(), TRUE, nullptr);
            progress->StartProgressDialog(nullptr, nullptr, PROGDLG_AUTOTIME | PROGDLG_NOMINIMIZE, nullptr);
        } else {
            output = fs::absolute(argv[2]);
            step = L"请指定新的 MP4 文件名，已有文件会保留";
            if (_wcsicmp(output.extension().c_str(), L".mp4")) CHECK(E_INVALIDARG);
            if (fs::exists(output)) CHECK(HRESULT_FROM_WIN32(ERROR_FILE_EXISTS));
        }
    }

    void update(LONGLONG time, LONGLONG total) {
        if (!progress) return;
        if (progress->HasUserCancelled()) CHECK(cancelled);
        if (total > 0) progress->SetProgress64(std::clamp(time, 0LL, total), total);
    }
    void stop() {
        if (progress) progress->StopProgressDialog();
        progress.Reset();
    }
};

struct Surface {
    ComPtr<ID3D11Device> device;
    ComPtr<ID3D11DeviceContext> ctx;
    ComPtr<ID3D11Texture2D> target, readback;
    Upscaler scaler;
    UINT w, h, ow, oh, angle;
    LONG stride;
    UINT codedHeight = 0;
    std::vector<BYTE> packed;

    void checkLayout(IMFMediaType* actual) {
        // H.264 解码输出可能按宏块补齐，例如 360 列变成 368 列。保留实际画面宽度。
        UINT cw = 0, ch = 0;
        GUID format{};
        CHECK(actual->GetGUID(MF_MT_SUBTYPE, &format));
        CHECK(MFGetAttributeSize(actual, MF_MT_FRAME_SIZE, &cw, &ch));
        if (cw != w || ch != h) {
            MFVideoArea visible{};
            CHECK(actual->GetBlob(MF_MT_MINIMUM_DISPLAY_APERTURE, reinterpret_cast<BYTE*>(&visible),
                                  sizeof(visible), nullptr));
            if (visible.Area.cx != LONG(w) || visible.Area.cy != LONG(h) ||
                visible.OffsetX.value || visible.OffsetY.value) CHECK(MF_E_INVALIDMEDIATYPE);
        }
        if (cw < w || ch < h || cw > 16384 || ch > 16384 || format != MFVideoFormat_RGB32)
            CHECK(MF_E_INVALIDMEDIATYPE);
        stride = LONG(MFGetAttributeUINT32(actual, MF_MT_DEFAULT_STRIDE, UINT(-LONG(cw * 4))));
        codedHeight = ch;
    }

    void init(IMFMediaType* pixels, Mode mode, UINT rotation) {
        CHECK(MFGetAttributeSize(pixels, MF_MT_FRAME_SIZE, &w, &h));
        if (!w || !h || w > 16384 || h > 16384) CHECK(MF_E_INVALIDMEDIATYPE);
        angle = rotation;
        const bool swap = angle == 90 || angle == 270;
        const UINT sw = swap ? h : w, sh = swap ? w : h;
        auto canvas = qingye::canvas(mode, sw < sh);
        ow = canvas.w;
        oh = canvas.h;
        checkLayout(pixels);
        packed.resize(size_t(w) * h * 4);
        CHECK(D3D11CreateDevice(nullptr, D3D_DRIVER_TYPE_HARDWARE, nullptr, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                                 nullptr, 0, D3D11_SDK_VERSION, &device, nullptr, &ctx));
        CHECK(scaler.init(device.Get()));
        CHECK(Upscaler::texture(device.Get(), ow, oh, &target));
        CHECK(scaler.prepare(device.Get(), target.Get(), sw, sh, Mode::Automatic, false));
        D3D11_TEXTURE2D_DESC d{};
        target->GetDesc(&d);
        d.Usage = D3D11_USAGE_STAGING;
        d.BindFlags = 0;
        d.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
        CHECK(device->CreateTexture2D(&d, nullptr, &readback));
    }

    void upload(const BYTE* row, LONG pitch) {
        if (pitch >= LONG(w * 4) && !angle) {
            ctx->UpdateSubresource(scaler.native.Get(), 0, nullptr, row, pitch, 0);
            return;
        }
        const bool swap = angle == 90 || angle == 270;
        for (UINT y = 0; y < h; ++y, row += pitch) {
            if (!angle) memcpy(packed.data() + size_t(y) * w * 4, row, w * 4);
            else for (UINT x = 0; x < w; ++x) {
                UINT i = angle == 90 ? x * h + (h - 1 - y) :
                         angle == 270 ? (w - 1 - x) * h + y : (h - 1 - y) * w + (w - 1 - x);
                memcpy(packed.data() + size_t(i) * 4, row + x * 4, 4);
            }
        }
        ctx->UpdateSubresource(scaler.native.Get(), 0, nullptr, packed.data(), (swap ? h : w) * 4, 0);
    }

    void read(IMFSample* input) {
        ComPtr<IMFMediaBuffer> buffer;
        CHECK(input->ConvertToContiguousBuffer(&buffer));
        ComPtr<IMF2DBuffer> rows;
        BYTE* bytes = nullptr;
        LONG pitch = 0;
        if (SUCCEEDED(buffer.As(&rows)) && SUCCEEDED(rows->Lock2D(&bytes, &pitch))) {
            const bool valid = std::abs(INT64(pitch)) >= w * 4;
            if (valid) upload(bytes, pitch);
            CHECK(rows->Unlock2D());
            if (!valid) CHECK(MF_E_INVALIDMEDIATYPE);
        } else {
            DWORD length = 0;
            CHECK(buffer->Lock(&bytes, nullptr, &length));
            const auto size = std::abs(INT64(stride));
            const bool valid = size >= w * 4 && length >= size * (codedHeight - 1) + w * 4;
            if (valid) upload(stride < 0 ? bytes + size * (codedHeight - 1) : bytes, stride);
            CHECK(buffer->Unlock());
            if (!valid) CHECK(MF_E_BUFFERTOOSMALL);
        }
        scaler.draw(ctx.Get());
        ctx->CopyResource(readback.Get(), target.Get());
    }

    ComPtr<IMFSample> download(LONGLONG time, LONGLONG duration) {
        ComPtr<IMFMediaBuffer> block;
        const DWORD pitch = ow * 4;
        CHECK(MFCreateMemoryBuffer(pitch * oh, &block));
        D3D11_MAPPED_SUBRESOURCE map{};
        CHECK(ctx->Map(readback.Get(), 0, D3D11_MAP_READ, 0, &map));
        BYTE* dst = nullptr;
        const HRESULT locked = block->Lock(&dst, nullptr, nullptr);
        if (SUCCEEDED(locked)) {
            const auto* src = static_cast<BYTE*>(map.pData);
            for (UINT y = 0; y < oh; ++y)
                memcpy(dst + (oh - 1 - y) * pitch, src + y * map.RowPitch, pitch);
        }
        ctx->Unmap(readback.Get(), 0);
        CHECK(locked);
        CHECK(block->Unlock());
        CHECK(block->SetCurrentLength(pitch * oh));
        ComPtr<IMFSample> sample;
        CHECK(MFCreateSample(&sample));
        CHECK(sample->AddBuffer(block.Get()));
        CHECK(sample->SetSampleTime(time));
        CHECK(sample->SetSampleDuration(duration));
        return sample;
    }
};

ComPtr<IMFMediaType> media(REFGUID major, REFGUID format) {
    ComPtr<IMFMediaType> type;
    CHECK(MFCreateMediaType(&type));
    CHECK(type->SetGUID(MF_MT_MAJOR_TYPE, major));
    CHECK(type->SetGUID(MF_MT_SUBTYPE, format));
    return type;
}

struct Source {
    ComPtr<IMFSourceReader> reader;
    ComPtr<IMFMediaType> pixels, audio;
    LONGLONG duration = 0, priming = 0;
    UINT num = 30, den = 1, angle = 0;
    DWORD videoIndex = MAXDWORD, audioIndex = MAXDWORD;

    void open(Job& job) {
        job.step = L"读取视频，请检查 Windows 是否支持该格式";
        ComPtr<IMFAttributes> attributes;
        CHECK(MFCreateAttributes(&attributes, 2));
        CHECK(attributes->SetUINT32(MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, TRUE));
        CHECK(MFCreateSourceReaderFromURL(job.input.c_str(), attributes.Get(), &reader));
        PROPVARIANT length{};
        if (SUCCEEDED(reader->GetPresentationAttribute(DWORD(MF_SOURCE_READER_MEDIASOURCE), MF_PD_DURATION, &length))
                && length.vt == VT_UI8) duration = length.uhVal.QuadPart;
        PropVariantClear(&length);
        CHECK(reader->SetStreamSelection(DWORD(MF_SOURCE_READER_ALL_STREAMS), FALSE));
        for (DWORD i = 0; ; ++i) {
            ComPtr<IMFMediaType> type;
            HRESULT hr = reader->GetNativeMediaType(i, 0, &type);
            if (hr == MF_E_INVALIDSTREAMNUMBER) break;
            CHECK(hr);
            GUID major{};
            CHECK(type->GetMajorType(&major));
            if (major == MFMediaType_Video && videoIndex == MAXDWORD) {
                videoIndex = i;
                angle = MFGetAttributeUINT32(type.Get(), MF_MT_VIDEO_ROTATION, 0);
                if (angle != 0 && angle != 90 && angle != 180 && angle != 270) CHECK(MF_E_INVALIDMEDIATYPE);
                UINT32 parW, parH;
                if (SUCCEEDED(MFGetAttributeRatio(type.Get(), MF_MT_PIXEL_ASPECT_RATIO, &parW, &parH))
                        && parW != parH) {
                    job.step = L"暂不支持非方形像素的视频";
                    CHECK(MF_E_INVALIDMEDIATYPE);
                }
                if (FAILED(MFGetAttributeRatio(type.Get(), MF_MT_FRAME_RATE, &num, &den)) || !num || !den) {
                    num = 30;
                    den = 1;
                }
            } else if (major == MFMediaType_Audio && !audio) {
                audio = type;
                audioIndex = i;
            }
        }
        if (videoIndex == MAXDWORD) CHECK(MF_E_INVALIDSTREAMNUMBER);
        CHECK(reader->SetStreamSelection(videoIndex, TRUE));
        auto rgb = media(MFMediaType_Video, MFVideoFormat_RGB32);
        CHECK(reader->SetCurrentMediaType(videoIndex, nullptr, rgb.Get()));
        CHECK(reader->GetCurrentMediaType(videoIndex, &pixels));
        if (audio) {
            job.step = L"读取音频，当前支持 AAC 音轨或无声视频";
            GUID format{};
            CHECK(audio->GetGUID(MF_MT_SUBTYPE, &format));
            if (format != MFAudioFormat_AAC) CHECK(MF_E_INVALIDMEDIATYPE);
            CHECK(reader->SetStreamSelection(audioIndex, TRUE));
            priming = qingye::mp4::priming(job.input, MFGetAttributeUINT32(audio.Get(), MF_MT_AUDIO_SAMPLES_PER_SECOND, 0));
        }
    }
};

void render(Job& job, const fs::path& tmp, IMFByteStream* file) {
    Source src;
    src.open(job);
    job.step = L"初始化显卡，请检查 Direct3D 11 驱动";
    Surface frame;
    frame.init(src.pixels.Get(), job.mode, src.angle);
    job.step = L"初始化 H.264 编码器，4K 不可用时可选择 2K";
    ComPtr<IMFAttributes> attrs;
    CHECK(MFCreateAttributes(&attrs, 2));
    CHECK(attrs->SetUINT32(MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, TRUE));
    CHECK(attrs->SetUINT32(MF_SINK_WRITER_DISABLE_THROTTLING, TRUE));
    ComPtr<IMFSinkWriter> writer;
    CHECK(MFCreateSinkWriterFromURL(tmp.c_str(), file, attrs.Get(), &writer));
    auto h264 = media(MFMediaType_Video, MFVideoFormat_H264);
    auto rgb = media(MFMediaType_Video, MFVideoFormat_RGB32);
    for (auto t : {h264.Get(), rgb.Get()}) {
        CHECK(t->SetUINT32(MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive));
        CHECK(MFSetAttributeSize(t, MF_MT_FRAME_SIZE, frame.ow, frame.oh));
        CHECK(MFSetAttributeRatio(t, MF_MT_FRAME_RATE, src.num, src.den));
        CHECK(MFSetAttributeRatio(t, MF_MT_PIXEL_ASPECT_RATIO, 1, 1));
    }
    CHECK(h264->SetUINT32(MF_MT_AVG_BITRATE, job.mode == Mode::Uhd ? 64000000 : 32000000));
    CHECK(h264->SetUINT32(MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High));
    CHECK(rgb->SetUINT32(MF_MT_DEFAULT_STRIDE, UINT(-LONG(frame.ow * 4))));
    DWORD video = 0, audio = 0;
    CHECK(writer->AddStream(h264.Get(), &video));
    CHECK(writer->SetInputMediaType(video, rgb.Get(), nullptr));
    if (src.audio) CHECK(writer->AddStream(src.audio.Get(), &audio));
    CHECK(writer->BeginWriting());
    bool videoDone = false, audioDone = !src.audio, any = false;
    LONGLONG audioOffset = 0;
    job.step = L"处理视频，请检查源文件、显卡和磁盘空间";
    while (!audioDone || !videoDone) {
        DWORD stream = 0, flags = 0;
        LONGLONG time = 0;
        ComPtr<IMFSample> sample;
        CHECK(src.reader->ReadSample(DWORD(MF_SOURCE_READER_ANY_STREAM), 0, &stream, &flags, &time, &sample));
        bool isVideo = stream == src.videoIndex;
        if (flags & MF_SOURCE_READERF_ERROR) CHECK(MF_E_INVALIDMEDIATYPE);
        if (isVideo && (flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED)) {
            ComPtr<IMFMediaType> actual;
            CHECK(src.reader->GetCurrentMediaType(stream, &actual));
            frame.checkLayout(actual.Get());
        }
        if (sample) {
            if (isVideo) {
                job.update(time, src.duration);
                LONGLONG duration = 0;
                if (FAILED(sample->GetSampleDuration(&duration)) || duration <= 0)
                    duration = 10000000LL * src.den / src.num;
                frame.read(sample.Get());
                auto enhanced = frame.download(time, duration);
                CHECK(writer->WriteSample(video, enhanced.Get()));
                any = true;
            } else if (stream == src.audioIndex) {
                // 部分 MP4 读取器把应跳过的负时间预卷帧放到了正时间。只校正已核实的偏移。
                if (src.priming) {
                    LONGLONG duration = 0;
                    if (SUCCEEDED(sample->GetSampleDuration(&duration)) &&
                        std::abs(duration - src.priming) <= 2 && std::abs(time - src.priming) <= 2)
                        audioOffset = time + src.priming;
                    src.priming = 0;
                }
                if (audioOffset) CHECK(sample->SetSampleTime(time - audioOffset));
                CHECK(writer->WriteSample(audio, sample.Get()));
            }
        }
        if (flags & MF_SOURCE_READERF_ENDOFSTREAM) {
            (isVideo ? videoDone : audioDone) = true;
            if (!videoDone || !audioDone) CHECK(src.reader->SetStreamSelection(stream, FALSE));
        }
    }
    if (!any) CHECK(MF_E_NO_VIDEO_SAMPLE_AVAILABLE);
    job.step = L"保存 MP4 文件";
    CHECK(writer->Finalize());
    job.update(src.duration, src.duration);
}

void run(Job& job, int argc, wchar_t** argv) {
    job.select(argc, argv);
    GUID id{};
    CHECK(CoCreateGuid(&id));
    wchar_t name[48]{};
    StringFromGUID2(id, name, 48);
    const fs::path tmp = job.output.parent_path() / (std::wstring(name) + L".mp4");
    job.step = L"创建输出文件，请检查文件夹权限和可用空间";
    ComPtr<IMFByteStream> output;
    CHECK(MFCreateFile(MF_ACCESSMODE_WRITE, MF_OPENMODE_FAIL_IF_EXIST, MF_FILEFLAGS_NONE, tmp.c_str(), &output));
    try {
        render(job, tmp, output.Get());
        output.Reset();
        if (!MoveFileW(tmp.c_str(), job.output.c_str())) CHECK(HRESULT_FROM_WIN32(GetLastError()));
    } catch (...) {
        output.Reset();
        DeleteFileW(tmp.c_str());
        throw;
    }
}

int convert(int argc, wchar_t** argv) {
    Job job;
    Error result{S_OK, 0};
    try {
        run(job, argc, argv);
    } catch (Error e) {
        result = e;
    } catch (const fs::filesystem_error& e) {
        result = {HRESULT_FROM_WIN32(e.code().value()), __LINE__};
    } catch (...) {
        result = {E_FAIL, __LINE__};
    }
    job.stop();
    if (result.code == cancelled) return 2;
    if (FAILED(result.code)) {
        wchar_t text[512];
        swprintf_s(text, L"%ls\n\n错误 0x%08lX  ·  %d", job.step, DWORD(result.code), result.line);
        if (job.interactive) MessageBoxW(nullptr, text, L"青野视频超分  ·  导出失败", MB_ICONERROR);
        else {
            _setmode(_fileno(stderr), _O_U8TEXT);
            fwprintf(stderr, L"%ls\n", text);
        }
        return 1;
    }
    if (job.interactive) {
        const auto message = L"已另存增强视频\n\n" + job.output.wstring() + L"\n\n打开所在文件夹？";
        if (MessageBoxW(nullptr, message.c_str(), L"青野视频超分  ·  导出完成",
                MB_YESNO | MB_ICONINFORMATION) == IDYES) {
            auto item = ILCreateFromPathW(job.output.c_str());
            if (item) {
                SHOpenFolderAndSelectItems(item, 0, nullptr, 0);
                ILFree(item);
            }
        }
    }
    return 0;
}
}

int wmain(int argc, wchar_t** argv) {
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    if (FAILED(CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE))) return 1;
    int result = 1;
    if (SUCCEEDED(MFStartup(MF_VERSION))) {
        result = convert(argc, argv);
        MFShutdown();
    } else if (argc <= 2) {
        MessageBoxW(nullptr, L"需要 Windows 媒体功能包才能处理视频。", L"青野视频超分", MB_ICONERROR);
    }
    CoUninitialize();
    return result;
}
