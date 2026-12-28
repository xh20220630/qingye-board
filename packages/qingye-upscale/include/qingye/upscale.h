#pragma once
#include <d3d11.h>
#include <d3dcompiler.h>
#include <wrl/client.h>
#include "geometry.h"
#include "shader.h"

namespace qingye {
using Microsoft::WRL::ComPtr;
#define QY_TRY(x) do { const HRESULT status_ = (x); if (FAILED(status_)) return status_; } while (false)

struct Pass {
    ComPtr<ID3D11ShaderResourceView> src;
    ComPtr<ID3D11RenderTargetView> dst;
    ComPtr<ID3D11Buffer> settings;
    D3D11_VIEWPORT viewport{};

    HRESULT bind(ID3D11Device* device, ID3D11Texture2D* from, ID3D11Texture2D* to,
                 Rect crop, Rect dest) {
        D3D11_TEXTURE2D_DESC d{};
        from->GetDesc(&d);
        QY_TRY(device->CreateShaderResourceView(from,nullptr,&src));
        QY_TRY(device->CreateRenderTargetView(to,nullptr,&dst));
        viewport={float(dest.x),float(dest.y),float(dest.w),float(dest.h),0,1};
        const float w=float(d.Width), h=float(d.Height);
        const float dims[]={1/w,1/h,(crop.w/w)/dest.w,(crop.h/h)/dest.h,
            crop.x/w,crop.y/h,crop.w/w,crop.h/h};
        D3D11_BUFFER_DESC bd{};
        bd.ByteWidth=sizeof(dims);
        bd.BindFlags=D3D11_BIND_CONSTANT_BUFFER;
        bd.Usage=D3D11_USAGE_IMMUTABLE;
        D3D11_SUBRESOURCE_DATA data{dims,0,0};
        return device->CreateBuffer(&bd,&data,&settings);
    }

    void run(ID3D11DeviceContext* ctx, ID3D11PixelShader* program, bool clear) const {
        if(clear) {
            const float black[]={0,0,0,1};
            ctx->ClearRenderTargetView(dst.Get(),black);
        }
        ctx->RSSetViewports(1,&viewport);
        ctx->OMSetRenderTargets(1,dst.GetAddressOf(),nullptr);
        ctx->PSSetConstantBuffers(0,1,settings.GetAddressOf());
        ctx->PSSetShaderResources(0,1,src.GetAddressOf());
        ctx->PSSetShader(program,nullptr,0);
        ctx->Draw(3,0);
        ID3D11ShaderResourceView* empty=nullptr;
        ctx->PSSetShaderResources(0,1,&empty);
        ctx->OMSetRenderTargets(0,nullptr,nullptr);
    }
};

// 由调用方提供独占的即时上下文。尺寸或画质变化时重建视图，逐帧路径不分配纹理、不回读。
struct Upscaler {
    ComPtr<ID3D11VertexShader> vertex;
    ComPtr<ID3D11PixelShader> detail, resolve, realtime;
    ComPtr<ID3D11SamplerState> linear;
    ComPtr<ID3D11Texture2D> native, intermediate;
    Pass first, second;
    Plan layout{};
    bool clearEdges=false;

    static HRESULT compile(const char* name, const char* profile, ID3DBlob** blob) {
        ComPtr<ID3DBlob> errors;
        HRESULT hr=D3DCompile(shader,sizeof(shader)-1,"qingye",nullptr,nullptr,name,profile,
                              D3DCOMPILE_OPTIMIZATION_LEVEL3,0,blob,&errors);
        if(FAILED(hr) && errors) OutputDebugStringA(static_cast<const char*>(errors->GetBufferPointer()));
        return hr;
    }

    HRESULT init(ID3D11Device* device, bool adaptive=false) {
        ComPtr<ID3DBlob> vs,ps,fit;
        QY_TRY(compile("vsMain","vs_5_0",&vs));
        QY_TRY(compile("enhance","ps_5_0",&ps));
        QY_TRY(compile("resolve","ps_5_0",&fit));
        QY_TRY(device->CreateVertexShader(vs->GetBufferPointer(),vs->GetBufferSize(),nullptr,&vertex));
        QY_TRY(device->CreatePixelShader(ps->GetBufferPointer(),ps->GetBufferSize(),nullptr,&detail));
        QY_TRY(device->CreatePixelShader(fit->GetBufferPointer(),fit->GetBufferSize(),nullptr,&resolve));
        if(adaptive) {
            ComPtr<ID3DBlob> quick;
            if(SUCCEEDED(compile("realtime","ps_5_0",&quick)))
                device->CreatePixelShader(quick->GetBufferPointer(),quick->GetBufferSize(),nullptr,&realtime);
        }
        D3D11_SAMPLER_DESC s{};
        s.Filter=D3D11_FILTER_MIN_MAG_MIP_LINEAR;
        s.AddressU=s.AddressV=s.AddressW=D3D11_TEXTURE_ADDRESS_CLAMP;
        s.ComparisonFunc=D3D11_COMPARISON_NEVER;
        s.MaxAnisotropy=1;
        s.MaxLOD=D3D11_FLOAT32_MAX;
        return device->CreateSamplerState(&s,&linear);
    }

    static HRESULT texture(ID3D11Device* dev, UINT w, UINT h, ID3D11Texture2D** out) {
        D3D11_TEXTURE2D_DESC d{};
        d.Width=w; d.Height=h;
        d.MipLevels=d.ArraySize=d.SampleDesc.Count=1;
        d.Format=DXGI_FORMAT_B8G8R8A8_UNORM;
        d.BindFlags=D3D11_BIND_RENDER_TARGET|D3D11_BIND_SHADER_RESOURCE;
        return dev->CreateTexture2D(&d,nullptr,out);
    }

    void unbind() {
        first=Pass{};
        second=Pass{};
    }

    HRESULT prepare(ID3D11Device* dev, ID3D11Texture2D* back, int w, int h, Mode mode, bool center) {
        unbind();
        D3D11_TEXTURE2D_DESC d{};
        back->GetDesc(&d);
        if(w<=0 || h<=0 || !d.Width || !d.Height) return E_INVALIDARG;
        layout=plan(w,h,d.Width,d.Height,mode,center);
        clearEdges=layout.viewport.w!=int(d.Width) || layout.viewport.h!=int(d.Height);
        D3D11_TEXTURE2D_DESC n{};
        if(native) native->GetDesc(&n);
        if(int(n.Width)!=w || int(n.Height)!=h) {
            native.Reset();
            QY_TRY(texture(dev,w,h,&native));
        }
        const auto& image=layout.render;
        if(image.sameSize(layout.viewport)) {
            intermediate.Reset();
            return first.bind(dev,native.Get(),back,layout.crop,layout.viewport);
        }
        D3D11_TEXTURE2D_DESC prev{};
        if(intermediate) intermediate->GetDesc(&prev);
        if(int(prev.Width)!=image.w || int(prev.Height)!=image.h) {
            intermediate.Reset();
            QY_TRY(texture(dev,image.w,image.h,&intermediate));
        }
        QY_TRY(first.bind(dev,native.Get(),intermediate.Get(),layout.crop,image));
        return second.bind(dev,intermediate.Get(),back,image,layout.viewport);
    }

    void draw(ID3D11DeviceContext* ctx, bool fast=false) const {
        ctx->IASetInputLayout(nullptr);
        ctx->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        ctx->VSSetShader(vertex.Get(),nullptr,0);
        ctx->PSSetSamplers(0,1,linear.GetAddressOf());
        first.run(ctx,fast && realtime ? realtime.Get() : detail.Get(),clearEdges && !second.dst);
        if(second.dst) second.run(ctx,resolve.Get(),clearEdges);
    }
};
#undef QY_TRY
}
