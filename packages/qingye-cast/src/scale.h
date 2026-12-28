#pragma once
#include <d3dcompiler.h>

// NV12 在源分辨率转成 RGB，仅在最后一步按实际画面视口进行缩放和亮度细节增强。
static const char scaleShader[] = R"shader(
Texture2D source : register(t0);
SamplerState linearClamp : register(s0);
cbuffer ViewSize : register(b0) { float2 texel; float2 pixel; };

struct Vertex { float4 pos: SV_POSITION; float2 uv: TEXCOORD0; };
Vertex vertexMain(uint id: SV_VertexID) {
    Vertex v;
    v.uv=float2((id << 1) & 2, id & 2);
    v.pos=float4(v.uv*float2(2,-2)+float2(-1,1),0,1);
    return v;
}

float3 readRgb(float2 uv) { return source.SampleLevel(linearClamp,uv,0).rgb; }

float3 cubic(float2 uv) {
    float2 p=uv/texel-0.5;
    float2 f=frac(p);
    float2 w0=f*(-0.5+f*(1.0-0.5*f));
    float2 w1=1.0+f*f*(-2.5+1.5*f);
    float2 w2=f*(0.5+f*(2.0-1.5*f));
    float2 w3=f*f*(0.5*f-0.5);
    float2 mid=w1+w2;
    float2 c=(floor(p)+0.5)*texel;
    float2 a=c-texel, b=c+texel*w2/mid, d=c+2.0*texel;
    float3 sum=0;
    sum+=w0.y*(w0.x*readRgb(a)+mid.x*readRgb(float2(b.x,a.y))+w3.x*readRgb(float2(d.x,a.y)));
    sum+=mid.y*(w0.x*readRgb(float2(a.x,b.y))+mid.x*readRgb(b)+w3.x*readRgb(float2(d.x,b.y)));
    sum+=w3.y*(w0.x*readRgb(float2(a.x,d.y))+mid.x*readRgb(float2(b.x,d.y))+w3.x*readRgb(d));
    return sum;
}

float3 area(float2 uv,float2 offset) {
    float2 diagonal=offset*float2(1,-1);
    return (readRgb(uv+offset)+readRgb(uv-offset)+readRgb(uv+diagonal)+readRgb(uv-diagonal))*0.25;
}

float4 pixelMain(Vertex v) : SV_TARGET {
    float2 p=v.uv;
    float scale=pixel.x/texel.x;
    float3 center;
    if(scale>2.4) {
        float2 q=pixel*0.25;
        float2 r=q*float2(1,-1);
        center=(area(p+q,q*0.5)+area(p-q,q*0.5)+area(p+r,q*0.5)+area(p-r,q*0.5))*0.25;
    } else if(scale>1.1) {
        center=area(p,0.25*pixel);
    } else {
        center=cubic(p);
    }
    float2 stepSize=max(texel,pixel);
    float3 avg=(readRgb(p+float2(stepSize.x,0))+readRgb(p-float2(stepSize.x,0))
              +readRgb(p+float2(0,stepSize.y))+readRgb(p-float2(0,stepSize.y)))*0.25;
    float luma=dot(center-avg,float3(0.2126,0.7152,0.0722));
    float detail=clamp(luma*0.52,-0.055,0.055)*smoothstep(0.005,0.035,abs(luma));
    return float4(saturate(center+detail),1);
}
)shader";

struct Scaler {
    ComPtr<ID3D11VertexShader> vertex;
    ComPtr<ID3D11PixelShader> pixel;
    ComPtr<ID3D11SamplerState> sampler;
    ComPtr<ID3D11Buffer> constants;
    ComPtr<ID3D11Texture2D> native;
    ComPtr<ID3D11ShaderResourceView> source;
    ComPtr<ID3D11RenderTargetView> target;
    D3D11_VIEWPORT view{};

    HRESULT init(ID3D11Device* dev) {
        ComPtr<ID3DBlob> vs, ps;
        CHECK(D3DCompile(scaleShader,sizeof(scaleShader)-1,nullptr,nullptr,nullptr,"vertexMain","vs_5_0",
            D3DCOMPILE_OPTIMIZATION_LEVEL3,0,&vs,nullptr));
        CHECK(D3DCompile(scaleShader,sizeof(scaleShader)-1,nullptr,nullptr,nullptr,"pixelMain","ps_5_0",
            D3DCOMPILE_OPTIMIZATION_LEVEL3,0,&ps,nullptr));
        CHECK(dev->CreateVertexShader(vs->GetBufferPointer(),vs->GetBufferSize(),nullptr,&vertex));
        CHECK(dev->CreatePixelShader(ps->GetBufferPointer(),ps->GetBufferSize(),nullptr,&pixel));
        D3D11_SAMPLER_DESC sd{};
        sd.Filter=D3D11_FILTER_MIN_MAG_MIP_LINEAR;
        sd.AddressU=sd.AddressV=sd.AddressW=D3D11_TEXTURE_ADDRESS_CLAMP;
        sd.ComparisonFunc=D3D11_COMPARISON_NEVER;
        sd.MaxAnisotropy=1;
        sd.MaxLOD=D3D11_FLOAT32_MAX;
        CHECK(dev->CreateSamplerState(&sd,&sampler));
        D3D11_BUFFER_DESC bd{};
        bd.ByteWidth=16;
        bd.BindFlags=D3D11_BIND_CONSTANT_BUFFER;
        CHECK(dev->CreateBuffer(&bd,nullptr,&constants));
        return S_OK;
    }

    HRESULT prepare(ID3D11Device* dev, ID3D11DeviceContext* ctx, ID3D11Texture2D* back,
                    UINT w, UINT h, const RECT& dest) {
        if (!native) {
            D3D11_TEXTURE2D_DESC d{};
            d.Width=w;
            d.Height=h;
            d.MipLevels=d.ArraySize=d.SampleDesc.Count=1;
            d.Format=DXGI_FORMAT_B8G8R8A8_UNORM;
            d.BindFlags=D3D11_BIND_RENDER_TARGET|D3D11_BIND_SHADER_RESOURCE;
            CHECK(dev->CreateTexture2D(&d,nullptr,&native));
            CHECK(dev->CreateShaderResourceView(native.Get(),nullptr,&source));
        }
        CHECK(dev->CreateRenderTargetView(back,nullptr,&target));
        view={FLOAT(dest.left),FLOAT(dest.top),FLOAT(dest.right-dest.left),FLOAT(dest.bottom-dest.top),0,1};
        const float dims[]={1.f/w,1.f/h,1.f/view.Width,1.f/view.Height};
        ctx->UpdateSubresource(constants.Get(),0,nullptr,dims,0,0);
        return S_OK;
    }

    void draw(ID3D11DeviceContext* ctx) {
        const float black[]={0,0,0,1};
        ctx->ClearRenderTargetView(target.Get(),black);
        ctx->OMSetRenderTargets(1,target.GetAddressOf(),nullptr);
        ctx->RSSetViewports(1,&view);
        ctx->IASetInputLayout(nullptr);
        ctx->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        ctx->VSSetShader(vertex.Get(),nullptr,0);
        ctx->PSSetShader(pixel.Get(),nullptr,0);
        ctx->PSSetConstantBuffers(0,1,constants.GetAddressOf());
        ctx->PSSetSamplers(0,1,sampler.GetAddressOf());
        ctx->PSSetShaderResources(0,1,source.GetAddressOf());
        ctx->Draw(3,0);
        ID3D11ShaderResourceView* clear=nullptr;
        ctx->PSSetShaderResources(0,1,&clear);
        ctx->OMSetRenderTargets(0,nullptr,nullptr);
    }
};
