"""Resolve public video pages without executing page scripts or using account cookies."""
import json
import re
from dataclasses import dataclass, field
from urllib.parse import urlsplit

from media import MAX_SECONDS

DESKTOP = ("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 "
           "(KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
MOBILE = ("Mozilla/5.0 (iPhone; CPU iPhone OS 17_5 like Mac OS X) AppleWebKit/605.1.15 "
          "(KHTML, like Gecko) Version/17.5 Mobile/15E148 Safari/604.1")
DOUYIN = {"douyin.com", "www.douyin.com", "m.douyin.com", "www.iesdouyin.com", "iesdouyin.com"}
BILIBILI = {"bilibili.com", "www.bilibili.com", "m.bilibili.com", "player.bilibili.com"}
SHORT = {"v.douyin.com", "b23.tv", "www.b23.tv", "bili2233.cn"}
BILI_API = "https://api.bilibili.com/x/"


@dataclass
class Video:
    site: str
    key: str
    part: int | None = None


@dataclass
class Playback:
    title: str
    headers: dict
    urls: list = field(default_factory=list)
    choices: list = field(default_factory=list)


def share_url(value):
    if not isinstance(value, str) or len(value) > 16384:
        raise ValueError("请输入网页地址或视频直链。")
    raw = value.strip()
    # 聊天工具可能转义冒号和点，手机分享文本则会在短链两侧夹带其他内容。
    clean = re.sub(r"\\([:./?&=_%-])", r"\1", raw)
    match = re.search(r"https?://[^\s<>\"'，。！？【】]+", clean, re.I)
    if match:
        link = match[0].rstrip("）】,;；")
        try:
            if urlsplit(link).hostname in DOUYIN | BILIBILI | SHORT:
                return link
        except ValueError:
            pass
    return raw


def identify(url):
    host = url.raw_host.lower().rstrip(".")
    if url.port not in (80, 443):
        return None
    if host in DOUYIN:
        path = re.fullmatch(r"/(?:share/)?(?:video|shipin)/([0-9]{10,22})/?", url.path)
        key = url.query.get("modal_id") or (path[1] if path else "")
        if re.fullmatch(r"[0-9]{10,22}", key):
            return Video("抖音", key)
        if url.path in ("", "/", "/jingxuan", "/discover") or "/search/" in url.path:
            raise ValueError("请先在抖音点开一条视频，再复制带 modal_id 的网址或作品分享链接。")
    if host in BILIBILI or host in ("b23.tv", "www.b23.tv"):
        path = re.fullmatch(r"/(?:video/)?(BV[a-zA-Z0-9]{10}|av[0-9]{1,19})/?", url.path)
        if path:
            key = path[1]
        elif host == "player.bilibili.com" and url.path == "/player.html":
            key = url.query.get("bvid") or "av" + url.query.get("aid", "")
            if not re.fullmatch(r"BV[a-zA-Z0-9]{10}|av[0-9]{1,19}", key):
                raise ValueError("请提供带 BV 或 av 编号的 B 站视频链接。")
        else:
            return None
        page = url.query.get("p") or url.query.get("page")
        if page and not re.fullmatch(r"[1-9][0-9]{0,4}", page):
            raise ValueError("B 站分 P 编号无效，请检查链接中的 p 参数。")
        return Video("B 站", key, int(page) if page else None)


def headers(agent, referer=None):
    result = {"User-Agent": agent, "Accept-Language": "zh-CN,zh;q=0.9"}
    if referer:
        result["Referer"] = referer
    return result


def check_duration(seconds):
    if isinstance(seconds, (int, float)) and seconds > MAX_SECONDS:
        raise ValueError("视频超过 2 小时，请分段导入。")


def title(value, default):
    return " ".join(value.split())[:120] if isinstance(value, str) and value.strip() else default


async def douyin(video, read):
    page = f"https://www.iesdouyin.com/share/video/{video.key}/"
    html = await read(page, headers(MOBILE))
    marker = re.search(r"(?:window\.)?_ROUTER_DATA\s*=\s*", html)
    try:
        state = json.JSONDecoder().raw_decode(html, marker.end())[0] if marker else {}
        loaders = state["loaderData"].values()
    except (KeyError, AttributeError, TypeError, ValueError, RecursionError):
        raise ValueError("抖音分享页未提供公开播放信息。请检查作品是否可公开播放，或导入本地视频。") from None
    for loader in loaders:
        info = loader.get("videoInfoRes") if isinstance(loader, dict) else None
        if not isinstance(info, dict) or info.get("status_code", 0) != 0:
            continue
        for item in info.get("item_list") or []:
            if not isinstance(item, dict) or str(item.get("aweme_id")) != video.key:
                continue
            media = item.get("video")
            if not isinstance(media, dict) or item.get("images"):
                raise ValueError("这条抖音作品没有可提取的视频，请选择视频作品。")
            check_duration((media.get("duration") or 0) / 1000)
            # 仅使用作品播放器的音视频地址，music.play_url 是配乐，不能代表解说原声。
            address = media.get("play_addr") or {}
            urls = address.get("url_list") if isinstance(address, dict) else None
            if isinstance(urls, list) and urls:
                return Playback(title(item.get("desc"), "抖音视频"), headers(MOBILE, page), urls)
    raise ValueError("抖音未提供这条作品的公开播放地址。请检查链接、作品权限或使用本地文件。")


async def bili_data(path, request_headers, read):
    raw = await read(BILI_API + path, request_headers)
    try:
        reply = json.loads(raw)
    except (ValueError, RecursionError):
        raise ValueError("B 站未返回播放信息。请检查视频是否公开，或改用本地文件。") from None
    if not isinstance(reply, dict):
        raise ValueError("B 站返回的播放信息格式异常。")
    code = reply.get("code")
    if code in (-412, -352):
        raise ValueError("B 站要求验证本次访问。请稍后重试或导入本地视频。")
    if code in (-404, 62002):
        raise ValueError("未找到 B 站视频，请确认视频编号和公开状态。")
    if code != 0 or not isinstance(reply.get("data"), dict):
        raise ValueError("B 站未提供公开播放信息，请检查视频权限或导入本地文件。")
    return reply["data"]


def bili_streams(data):
    if data.get("is_preview") or data.get("is_drm"):
        raise ValueError("B 站只提供试看或受保护的内容，无法提取完整音轨。")
    check_duration((data.get("timelength") or 0) / 1000)
    dash = data.get("dash") or {}
    streams = [s for s in dash.get("audio") or [] if isinstance(s, dict)]
    if streams:
        streams.sort(key=lambda s: s.get("bandwidth") or 0, reverse=True)
    else:
        streams = data.get("durl") or []
        if len(streams) > 1:
            raise ValueError("B 站返回了多个视频分段，请使用完整本地文件，避免只导入第一段。")
    urls = []
    for stream in streams:
        primary = stream.get("baseUrl") or stream.get("base_url") or stream.get("url")
        backups = stream.get("backupUrl") or stream.get("backup_url") or []
        urls.extend(u for u in (primary, *backups) if isinstance(u, str) and u.startswith("https://"))
    if not urls:
        raise ValueError("B 站未返回独立音轨或完整视频，请确认视频可公开播放。")
    # 优先用常规 HTTPS CDN，避免依赖客户端边缘节点的特殊端口。
    return sorted(dict.fromkeys(urls), key=lambda u: ":" in urlsplit(u).netloc)


async def bilibili(video, read):
    page = f"https://www.bilibili.com/video/{video.key}/"
    request_headers = headers(DESKTOP, page)
    query = "bvid=" + video.key if video.key.startswith("BV") else "aid=" + video.key[2:]
    data = await bili_data("web-interface/view?" + query, request_headers, read)
    pages = data.get("pages") or [dict(page=1, cid=data.get("cid"), duration=data.get("duration"))]
    name = title(data.get("title"), "B 站视频")
    if not video.part and len(pages) > 1:
        choices = []
        for part in pages[:30]:
            number = part["page"]
            choices.append(dict(url=page + f"?p={number}", name=title(part.get("part"), name),
                                host="B 站", type=f"P{number}"))
        return Playback(name, request_headers, choices=choices)
    part = next((p for p in pages if p.get("page") == (video.part or 1)), None)
    if not part or not str(part.get("cid", "")).isdigit():
        raise ValueError("找不到指定的 B 站分 P，请检查链接或重新选择分集。")
    check_duration(part.get("duration"))
    if len(pages) > 1:
        name = f"P{video.part} · " + title(part.get("part"), name)
    play = await bili_data(f"player/playurl?{query}&cid={part['cid']}&fnval=16&fnver=0&qn=64",
                           request_headers, read)
    return Playback(name, request_headers, bili_streams(play))
