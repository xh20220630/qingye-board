#pragma once

namespace qingye {
inline constexpr char shader[] = R"hlsl(
Texture2D image : register(t0);
SamplerState linearClamp : register(s0);
cbuffer Settings : register(b0) {
    float2 texel;
    float2 pixel;
    float2 origin;
    float2 extent;
};
struct Vertex {float4 pos : SV_POSITION; float2 uv : TEXCOORD0;};
Vertex vsMain(uint id : SV_VertexID) {
    Vertex v;
    v.uv = float2((id<<1)&2, id&2);
    v.pos = float4(v.uv*float2(2,-2)+float2(-1,1),0,1);
    return v;
}
float3 tap(float2 p) {
    // 取样不能越过用户指定的画面区域，否则上下字幕和黑边会渗进边缘。
    float2 uv = clamp(p, origin+texel*0.5, origin+extent-texel*0.5);
    return image.SampleLevel(linearClamp,uv,0).rgb;
}
float luma(float3 c) { return dot(c,float3(0.2126,0.7152,0.0722)); }
float3 area4(float2 p,float2 d) {
    float2 e=d*float2(1,-1);
    return 0.25*(tap(p-d)+tap(p+d)+tap(p-e)+tap(p+e));
}
float3 reduce(float2 p) {
    float2 q=pixel*0.25;
    if (pixel.x<texel.x*2.25) return area4(p,q);
    float2 r=q*float2(1,-1);
    return 0.25*(area4(p+q,q*.5)+area4(p-q,q*.5)+area4(p+r,q*.5)+area4(p-r,q*.5));
}
float4 cubicWeights(float x) {
    float x2=x*x, x3=x2*x;
    return float4(-.5*x+x2-.5*x3,1-2.5*x2+1.5*x3,.5*x+2*x2-1.5*x3,.5*x3-.5*x2);
}
float3 reconstruct(float2 uv, out float4 adjacent) {
    float2 z=uv/texel-.5;
    float2 f=frac(z), c=(floor(z)+.5)*texel;
    float4 wx=cubicWeights(f.x), wy=cubicWeights(f.y);
    float3 v=0;
    float y[16];
    float3 lo=1, hi=0;
    [unroll] for (int j=0;j<4;j++) {
        float3 row=0;
        [unroll] for (int i=0;i<4;i++) {
            float3 s=tap(c+float2(i-1,j-1)*texel);
            y[4*j+i]=luma(s);
            row+=s*wx[i];
            if (i>=1 && i<=2 && j>=1 && j<=2) {
                lo=min(lo,s); hi=max(hi,s);
            }
        }
        v+=row*wy[j];
    }
    // 复用同一批 4×4 样本，四个相邻像素的亮度无需再读纹理。
    float4 rows0=lerp(float4(y[0],y[1],y[2],y[3]),float4(y[4],y[5],y[6],y[7]),f.y);
    float4 rows1=lerp(float4(y[4],y[5],y[6],y[7]),float4(y[8],y[9],y[10],y[11]),f.y);
    float4 rows2=lerp(float4(y[8],y[9],y[10],y[11]),float4(y[12],y[13],y[14],y[15]),f.y);
    adjacent=lerp(float4(rows1.x,rows1.z,rows0.y,rows2.y),
                  float4(rows1.y,rows1.w,rows0.z,rows2.z),f.x);
    // 对角线两侧的差异决定沿哪条边插值。纹理、交点和近水平线保留三次重建。
    float along=abs(y[0]-y[5])+abs(y[5]-y[10])+abs(y[10]-y[15])
        +abs(y[1]-y[6])+abs(y[4]-y[9])+abs(y[6]-y[11])+abs(y[9]-y[14]);
    float across=abs(y[3]-y[6])+abs(y[6]-y[9])+abs(y[9]-y[12])
        +abs(y[2]-y[5])+abs(y[7]-y[10])+abs(y[5]-y[8])+abs(y[10]-y[13]);
    float confidence=smoothstep(.25,.88,abs(along-across)/(.05+along+across));
    float bilerp=lerp(lerp(y[5],y[6],f.x),lerp(y[9],y[10],f.x),f.y);
    float crossDelta=y[5]+y[10]-y[6]-y[9];
    float triA=min(f.x,f.y)-f.x*f.y;
    float triB=max(0,f.x+f.y-1)-f.x*f.y;
    float directed=bilerp+crossDelta*(along<across ? triA : triB);
    v+=confidence*(directed-luma(v));
    return clamp(v,lo-.002,hi+.002);
}
float4 enhance(Vertex v) : SV_TARGET {
    float2 p=origin+v.uv*extent;
    float footprint=max(pixel.x/texel.x,pixel.y/texel.y);
    float3 c;
    float2 d=max(texel,pixel);
    float4 adjacent;
    [branch] if(footprint<.998) c=reconstruct(p,adjacent);
    else {
        c=footprint>1.12 ? reduce(p) : tap(p);
        adjacent=float4(luma(tap(p-float2(d.x,0))),luma(tap(p+float2(d.x,0))),
                        luma(tap(p-float2(0,d.y))),luma(tap(p+float2(0,d.y))));
    }
    // 只增强亮度，避免彩色轮廓。
    float a=adjacent.x, b=adjacent.y, u=adjacent.z, l=adjacent.w;
    float center=luma(c);
    float low=min(center,min(min(a,b),min(u,l)));
    float high=max(center,max(max(a,b),max(u,l)));
    float span=high-low;
    float fine=center-(a+b+u+l)*.25;
    float wide=center-luma(area4(p,d*1.65));
    float clean=smoothstep(.017,.096,span);
    float limit=min(.043,span*.20);
    float strength=clean*(1-.68*smoothstep(.35,.82,span));
    float detail=clamp((fine*.48+wide*.16)*strength,-limit,limit);
    detail=clamp(detail,(low-center)*.62-.004,(high-center)*.62+.004);
    return float4(saturate(c+detail),1);
}
// 高负载时合并双三次核中间两个同号权重，用双线性采样完成 9 点重建。
float4 realtime(Vertex v) : SV_TARGET {
    float2 p=origin+v.uv*extent;
    float footprint=max(pixel.x/texel.x,pixel.y/texel.y);
    if(footprint>1.12) return float4(reduce(p),1);
    float2 z=p/texel-.5, f=frac(z), base=(floor(z)+.5)*texel;
    float4 wx=cubicWeights(f.x), wy=cubicWeights(f.y);
    float2 mid=float2(wx.y+wx.z,wy.y+wy.z);
    float2 c=base+texel*float2(wx.z,wy.z)/mid;
    float2 a=base-texel, b=base+texel*2;
    float3 m=tap(c), left=tap(float2(a.x,c.y)), right=tap(float2(b.x,c.y));
    float3 top=tap(float2(c.x,a.y)), bot=tap(float2(c.x,b.y));
    float3 row0=wx.x*tap(a)+mid.x*top+wx.w*tap(float2(b.x,a.y));
    float3 row1=wx.x*left+mid.x*m+wx.w*right;
    float3 row2=wx.x*tap(float2(a.x,b.y))+mid.x*bot+wx.w*tap(b);
    float3 rgb=wy.x*row0+mid.y*row1+wy.w*row2;
    float3 lo=min(m,min(min(left,right),min(top,bot)));
    float3 hi=max(m,max(max(left,right),max(top,bot)));
    float span=luma(hi-lo);
    float fine=luma(m-.25*(left+right+top+bot));
    float gain=.22*smoothstep(.02,.10,span)*(1-.8*smoothstep(.25,.78,span));
    return float4(saturate(clamp(rgb+clamp(fine*gain,-.028,.028),lo-.002,hi+.002)),1);
}
float4 resolve(Vertex v) : SV_TARGET {
    float2 p=origin+v.uv*extent;
    return float4(pixel.x>texel.x*1.12 ? reduce(p) : tap(p),1);
}
)hlsl";
}
