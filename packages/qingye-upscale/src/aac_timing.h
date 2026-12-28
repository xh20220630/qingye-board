#pragma once
#include <cstdint>
#include <cstring>
#include <filesystem>
#include <fstream>

namespace qingye::mp4 {
struct Box {
    std::streamoff start = 0, end = 0;
};

inline uint32_t be32(const uint8_t* p) {
    return uint32_t(p[0]) << 24 | uint32_t(p[1]) << 16 | uint32_t(p[2]) << 8 | p[3];
}

inline bool read(std::ifstream& file, Box b, uint8_t* data, int n) {
    return b.end - b.start >= n && file.seekg(b.start) && file.read(reinterpret_cast<char*>(data), n);
}

inline Box find(std::ifstream& file, Box region, const char* kind) {
    for (int count = 0; count < 1024; ++count) {
        uint8_t header[16]{};
        if (!read(file, region, header, 8)) break;
        uint64_t length = be32(header);
        int prefix = 8;
        if (length == 1) {
            if (!read(file, region, header, 16)) break;
            length = (uint64_t(be32(header + 8)) << 32) | be32(header + 12);
            prefix = 16;
        }
        if (length < unsigned(prefix) || length > uint64_t(region.end - region.start)) break;
        const auto end = region.start + std::streamoff(length);
        if (!std::memcmp(header + 4, kind, 4)) return {region.start + prefix, end};
        region.start = end;
    }
    return {};
}

// 只识别单条、正常速率、恰好跳过一个 AAC-LC 预卷帧的编辑表。
// 多段剪辑和人为延迟的音轨保留系统时间轴。
inline int64_t priming(const std::filesystem::path& path, uint32_t rate) {
    if (!rate) return 0;
    std::ifstream file(path, std::ios::binary | std::ios::ate);
    if (!file) return 0;
    auto movie = find(file, {0, file.tellg()}, "moov");
    for (int i = 0; i < 64; ++i) {
        const auto track = find(file, movie, "trak");
        if (!track.end) break;
        movie.start = track.end;
        auto media = find(file, track, "mdia");
        uint8_t data[20]{};
        if (!read(file, find(file, media, "hdlr"), data, 12) || std::memcmp(data + 8, "soun", 4)) continue;
        if (!read(file, find(file, media, "mdhd"), data, 16) || data[0] || be32(data + 12) != rate)
            return 0;
        auto edits = find(file, find(file, track, "edts"), "elst");
        if (read(file, edits, data, 20) && !data[0] && be32(data + 4) == 1 &&
            be32(data + 12) == 1024 && be32(data + 16) == 65536)
            return 1024LL * 10000000 / rate;
        return 0;
    }
    return 0;
}
}
