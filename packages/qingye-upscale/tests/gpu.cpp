#define NOMINMAX
#include <windows.h>
#include <qingye/upscale.h>
#include <cstdio>
#include <vector>
#include <cstdlib>
#include <cstdint>
#include <algorithm>

using namespace qingye;
static void check(HRESULT r) {
    if(FAILED(r)) { std::fprintf(stderr,"HRESULT %08lx\n",r);std::exit(2); }
}
static void test(bool ok) { if(!ok){std::fprintf(stderr,"validation failed\n"); std::exit(3);} }
static void geometry() {
    test(displayMode(1920,1080)==Mode::Automatic);
    test(displayMode(2560,1440)==Mode::Qhd);
    test(displayMode(2160,3840)==Mode::Uhd);
    test(displayMode(3440,1440)==Mode::Qhd);
    for(int w: {320,726,1162,1264,1920,2560,3840}) for(int h: {720,1080,1440,2780}) {
        for(auto mode: {Mode::Automatic,Mode::Qhd,Mode::Uhd}) for(bool focus:{false,true}) {
            auto p=plan(w,h,1571,812,mode,focus);
            test(p.crop.x>=0 && p.crop.y>=0 && p.crop.x+p.crop.w<=w && p.crop.y+p.crop.h<=h);
            test(p.viewport.w<=1571 && p.viewport.h<=812 && p.render.w>0 && p.render.h>0);
            test(std::abs(1.-double(p.render.w)*p.crop.h/p.render.h/p.crop.w)<.006);
            if(mode==Mode::Automatic) test(p.render.sameSize(p.viewport));
            if(focus) test(std::abs(double(p.crop.w)/p.crop.h-16./9)<.015);
        }
    }
    auto p=plan(1080,1920,2560,1440,Mode::Uhd,false);
    test(p.render.w==2160 && p.render.h==3840 && p.viewport.w==810 && p.viewport.x==875);
    test(plan(1920,1080,800,600,Mode::Qhd,false).render.w==2560);
}
int main() {
    geometry();
    ComPtr<ID3D11Device> dev;
    ComPtr<ID3D11DeviceContext> ctx;
    check(D3D11CreateDevice(nullptr,D3D_DRIVER_TYPE_HARDWARE,nullptr,D3D11_CREATE_DEVICE_BGRA_SUPPORT,
        nullptr,0,D3D11_SDK_VERSION,&dev,nullptr,&ctx));
    Upscaler scaler;
    check(scaler.init(dev.Get(),true));
    test(scaler.realtime!=nullptr);
    auto query=[&](D3D11_QUERY type) {
        D3D11_QUERY_DESC desc{type,0};
        ComPtr<ID3D11Query> q;
        check(dev->CreateQuery(&desc,&q));return q;
    };
    auto result=[&](ID3D11Query* q, auto* data) {
        HRESULT r;
        while((r=ctx->GetData(q,data,sizeof(*data),0))==S_FALSE) Sleep(1);
        check(r);
    };
    auto run=[&](int w,int h,int outW,int outH, Mode mode, bool center, bool fast=false) {
        ComPtr<ID3D11Texture2D> back;
        check(Upscaler::texture(dev.Get(),outW,outH,&back));
        check(scaler.prepare(dev.Get(),back.Get(),w,h,mode,center));
        auto reused=scaler.intermediate;
        check(scaler.prepare(dev.Get(),back.Get(),w,h,mode,center));
        test(reused.Get()==scaler.intermediate.Get());
        std::vector<uint32_t> pixels(w*h);
        for(int y=0;y<h;y++) for(int x=0;x<w;x++){
            int v=x<w/3 ? 96 : (x*2+y)%48<24 ? 216:40;
            pixels[y*w+x]=0xff000000u+v*0x10101u;
        }
        ctx->UpdateSubresource(scaler.native.Get(),0,nullptr,pixels.data(),w*4,0);
        for(int i=0;i<5;i++) scaler.draw(ctx.Get(),fast);
        const int count=40;
        std::vector<ComPtr<ID3D11Query>> stamps;
        for(int i=0;i<=count;i++) stamps.push_back(query(D3D11_QUERY_TIMESTAMP));
        auto range=query(D3D11_QUERY_TIMESTAMP_DISJOINT);
        ctx->Begin(range.Get());
        ctx->End(stamps[0].Get());
        for(int i=1;i<=count;i++) {
            scaler.draw(ctx.Get(),fast);
            ctx->End(stamps[i].Get());
        }
        ctx->End(range.Get());
        D3D11_QUERY_DATA_TIMESTAMP_DISJOINT timer{};
        result(range.Get(),&timer);
        test(!timer.Disjoint && timer.Frequency);
        UINT64 last=0;
        std::vector<double> ms;
        for(auto& q: stamps) {
            UINT64 now=0;result(q.Get(),&now);
            if(last) ms.push_back(double(now-last)*1000/timer.Frequency);
            last=now;
        }
        test(ms.size()==count);
        std::sort(ms.begin(),ms.end());
        auto r=scaler.layout.render;
        if(fast) std::printf("realtime ");
        std::printf("%dx%d %s-> %dx%d -> %dx%d  GPU P50 %.3f ms P95 %.3f ms\n",
            w,h,center?"crop ":"",r.w,r.h,outW,outH,ms[count/2],ms[count*95/100-1]);
        D3D11_TEXTURE2D_DESC d{}; back->GetDesc(&d);
        d.Usage=D3D11_USAGE_STAGING;d.BindFlags=0;d.CPUAccessFlags=D3D11_CPU_ACCESS_READ;
        ComPtr<ID3D11Texture2D> read;
        check(dev->CreateTexture2D(&d,nullptr,&read));
        ctx->CopyResource(read.Get(),back.Get());
        D3D11_MAPPED_SUBRESOURCE m{};
        check(ctx->Map(read.Get(),0,D3D11_MAP_READ,0,&m));
        auto v=scaler.layout.viewport;
        const auto row=(const unsigned char*)m.pData+(v.y+v.h/2)*m.RowPitch;
        if(v.x>0) test(row[0]==0);
        test(std::abs(int(row[4*(v.x+v.w/10)])-96)<=1);
        int low=255, high=0;
        for(int i=v.x;i<v.x+v.w;i++) {
            test(row[i*4]==row[i*4+1] && row[i*4]==row[i*4+2]);
            low=std::min(low,int(row[i*4]));high=std::max(high,int(row[i*4]));
        }
        test(low>=36 && low<=46 && high<=220 && high>=210);
        ctx->Unmap(read.Get(),0);
    };
    run(1280,720,2560,1440,Mode::Qhd,false);
    run(1920,1080,2560,1440,Mode::Qhd,false);
    run(1920,1080,3840,2160,Mode::Uhd,false);
    run(1264,2780,2560,1350,Mode::Qhd,false);
    run(1264,2780,2560,1350,Mode::Automatic,false);
    run(1264,2780,2560,1350,Mode::Qhd,true);
    run(1162,2560,2560,1350,Mode::Uhd,false);
    run(2560,1440,2560,1440,Mode::Automatic,false);
    run(1920,1080,3840,2160,Mode::Uhd,false,true);
    run(1264,2780,2560,1350,Mode::Uhd,false,true);
    run(1264,2780,2560,1350,Mode::Uhd,true,true);
    return 0;
}
