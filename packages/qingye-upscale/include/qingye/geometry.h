#pragma once
#include <algorithm>
#include <cmath>

namespace qingye {

enum class Mode : unsigned { Standard, Automatic, Qhd, Uhd };

inline Mode displayMode(int w, int h) {
    const int shortEdge = (std::min)(w, h);
    return shortEdge >= 2160 ? Mode::Uhd : shortEdge >= 1440 ? Mode::Qhd : Mode::Automatic;
}

struct Rect {
    int x, y, w, h;
    bool sameSize(const Rect& r) const { return w == r.w && h == r.h; }
};

struct Plan {
    Rect crop, render, viewport;
};

inline Rect fit(int w, int h, int maxW, int maxH) {
    const double scale = (std::min)(double(maxW) / w, double(maxH) / h);
    const int ow = (std::max)(1, int(std::lround(scale * w)));
    const int oh = (std::max)(1, int(std::lround(scale * h)));
    return {(maxW - ow) / 2, (maxH - oh) / 2, ow, oh};
}

inline Rect canvas(Mode mode, bool portrait) {
    const int w = mode == Mode::Uhd ? 3840 : 2560;
    const int h = mode == Mode::Uhd ? 2160 : 1440;
    return portrait ? Rect{0,0,h,w} : Rect{0,0,w,h};
}

inline Plan plan(int w, int h, int outW, int outH, Mode mode, bool center) {
    Rect crop = center ? fit(16, 9, w, h) : Rect{0, 0, w, h};
    Rect view = fit(crop.w, crop.h, outW, outH);
    Rect render = {0, 0, view.w, view.h};
    if (mode == Mode::Qhd || mode == Mode::Uhd) {
        Rect target = canvas(mode, crop.w < crop.h);
        render = fit(crop.w, crop.h, target.w, target.h);
        render.x = render.y = 0;
    }
    return {crop, render, view};
}
}
