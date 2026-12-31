"""Resolve public media and spool one bounded response or upload."""
import asyncio
import ipaddress
import re
import socket
from contextlib import nullcontext
from html.parser import HTMLParser
from urllib.parse import urljoin

import aiohttp
from yarl import URL

import platform_media as platforms
from media import MAX_INPUT_BYTES

MAX_HTML = 4 * 1024 ** 2
CHUNK = 128 * 1024
PROXY_POOL = ipaddress.ip_network("198.18.0.0/15")


def public_address(host):
    address = ipaddress.ip_address(host)
    if isinstance(address, ipaddress.IPv6Address):
        if address.ipv4_mapped:
            address = address.ipv4_mapped
        elif address.sixtofour or address.teredo or address in ipaddress.ip_network("64:ff9b::/96"):
            return False
    return address.is_global and not (address.is_multicast or address.is_reserved or address.is_loopback)


def web_url(value):
    if not isinstance(value, str) or len(value) > 16384:
        raise ValueError("请输入网页地址或视频直链。")
    try:
        value = value.strip().split("#", 1)[0]
        url = URL(value)
        if (url.scheme not in ("http", "https") or not url.host or not url.port or
                url.user is not None or url.password is not None):
            raise ValueError
    except (ValueError, UnicodeError):
        raise ValueError("请使用不含账号密码的 HTTP 或 HTTPS 地址。") from None
    try:
        ipaddress.ip_address(url.host)
    except ValueError:
        host = url.raw_host.lower().rstrip(".")
        if "." not in host or host.endswith((".localhost", ".local", ".internal", ".home", ".lan")):
            raise ValueError("仅支持公网地址。")
    else:
        if not public_address(url.host):
            raise ValueError("仅支持公网地址。")
    # 保留 CDN 签名里的原始转义形式，主机和路径继续使用 URL 解析后的值。
    query = value.partition("?")[2]
    if query and query.isascii() and query.isprintable() and " " not in query:
        return URL(str(url.with_query(None)) + "?" + query, encoded=True)
    return url


def public_socket(info, url):
    # 校验实际将要连接的 IP，覆盖重定向、DNS 别名和非标准数字地址。
    family, kind, proto, _, address = info
    # 部分 TUN 代理用保留测试网段映射域名。只允许带证书校验的 HTTPS 域名走该映射。
    proxy_domain = (url.scheme == "https" and url.port == 443 and
                    url.raw_host.rstrip(".").split(".")[-1].isalpha() and
                    ipaddress.ip_address(address[0]) in PROXY_POOL)
    if not public_address(address[0]) and not proxy_domain:
        raise ValueError("仅支持公网地址，无法访问本机或内网资源。")
    return socket.socket(family, kind, proto)


class Videos(HTMLParser):
    def __init__(self):
        super().__init__()
        self.base = None
        self.video = None
        self.items = []

    def handle_starttag(self, tag, attrs):
        fields = dict(attrs)
        if tag == "base" and self.base is None:
            self.base = fields.get("href")
        if tag == "video":
            self.video = fields.get("title") or fields.get("aria-label") or ""
        if self.video is not None and tag in ("video", "source") and len(self.items) < 200:
            src = fields.get("src") or fields.get("data-src")
            if src:
                self.items.append((src, self.video, fields.get("type") or ""))

    def handle_endtag(self, tag):
        if tag == "video":
            self.video = None


def discover(html, page):
    parser = Videos()
    parser.feed(html)
    parser.close()
    base = urljoin(str(page), parser.base or "")
    results = {}
    for src, title, mime in parser.items:
        try:
            url = web_url(urljoin(base, src.strip()))
        except ValueError:
            continue
        label = title.strip() or url.name or "视频"
        results.setdefault(str(url), dict(url=str(url), name=label[:80], host=url.host, type=mime[:48]))
        if len(results) == 30:
            break
    if not results:
        raise ValueError("网页中没有可直接读取的 video 或 source 地址。动态播放器、blob 或需要登录的页面请改用视频直链或本地文件。")
    return list(results.values())


class TransferError(ValueError):
    """A different CDN URL for the same media may still work."""


def check_response(response):
    status = response.status
    if status == 200:
        return
    if status == 206:
        span = re.fullmatch(r"bytes 0-([0-9]+)/([0-9]+)", response.headers.get("Content-Range", ""))
        if span and int(span[1]) + 1 == int(span[2]):
            return int(span[2])
        raise TransferError("只收到部分音频，请重新获取视频链接。")
    if status in (401, 403, 412, 444, 429):
        raise TransferError(f"网站拒绝访问（HTTP {status}）。请确认视频能公开播放，稍后重试或导入本地文件。")
    if status in (502, 503, 504):
        raise TransferError(f"网站暂时不可用（HTTP {status}），请稍后重试或检查网络代理。")
    raise TransferError(f"网站返回 HTTP {status}，请检查地址或重新获取链接。")


async def read_response(response, target, entry, progress=None):
    expected = check_response(response)
    if response.content_type in ("application/vnd.apple.mpegurl", "application/x-mpegurl",
                                  "application/dash+xml"):
        raise ValueError("该地址是播放清单，请提供单个视频文件的直链。")
    if target and not entry and response.content_type in ("application/json", "text/plain"):
        raise TransferError("播放地址未返回媒体，请更新视频分享链接。")
    is_page = target is None or response.content_type in ("text/html", "application/xhtml+xml")
    if max(expected or 0, response.content_length or 0) > (MAX_HTML if is_page else MAX_INPUT_BYTES):
        raise ValueError("网页超过 4 MiB。" if is_page else "视频超过 1 GiB，请分段导入。")
    size = 0
    page = bytearray()
    if progress is not None and not is_page:
        progress.update(stage="download", received=0, total=expected or response.content_length)
    with target.open("wb") if target else nullcontext() as file:
        async for block in response.content.iter_chunked(CHUNK):
            if not size and block.lstrip().lower().startswith((b"<!doctype html", b"<html", b"<video")):
                is_page = True
            size += len(block)
            if is_page:
                if target and not entry:
                    raise TransferError("播放地址返回了网页，请更新视频分享链接。")
                if size > MAX_HTML:
                    raise ValueError("网页超过 4 MiB。")
                page.extend(block)
            elif size > MAX_INPUT_BYTES:
                raise ValueError("视频超过 1 GiB，请分段导入。")
            else:
                file.write(block)
                if progress is not None:
                    progress["received"] = size
    if not size or (expected and expected != size):
        raise TransferError("网站返回空文件或资源不完整，请更新链接。")
    if not is_page:
        return {}
    try:
        html = page.decode(response.charset or "utf-8", "replace")
    except LookupError:
        html = page.decode("utf-8", "replace")
    return {"choices": discover(html, response.url)} if entry else html


async def fetch(value, headers=None, *, target=None, entry=False, progress=None):
    url = web_url(value)
    timeout = aiohttp.ClientTimeout(total=900 if target else 30, connect=15, sock_read=30)
    connector = aiohttp.TCPConnector(socket_factory=lambda info: public_socket(info, url), force_close=True)
    retried = False
    try:
        async with aiohttp.ClientSession(connector=connector, timeout=timeout,
                                         cookie_jar=aiohttp.DummyCookieJar(),
                                         headers={"Accept-Encoding": "identity"}) as session:
            for _ in range(6):
                # 短链跳到作品页后重新识别。平台返回的媒体地址只作下载，不能再触发解析。
                if entry and (video := platforms.identify(url)):
                    return await platform_video(video, target, progress)
                if not entry and url.scheme != "https":
                    raise TransferError("平台未返回安全的 HTTPS 播放地址。")
                request_headers = headers
                if entry and url.raw_host in platforms.SHORT:
                    agent = platforms.MOBILE if url.raw_host == "v.douyin.com" else platforms.DESKTOP
                    request_headers = platforms.headers(agent)
                async with session.get(url, headers=request_headers, allow_redirects=False) as response:
                    if response.status in (301, 302, 303, 307, 308) and response.headers.get("Location"):
                        url = web_url(urljoin(str(url), response.headers["Location"]))
                        continue
                    if response.status in (502, 503, 504) and not retried:
                        retried = True
                        await asyncio.sleep(0.4)
                        continue
                    return await read_response(response, target, entry, progress)
            raise TransferError("网站跳转次数过多，请提供最终视频链接。")
    except (aiohttp.ClientError, asyncio.TimeoutError):
        raise TransferError("下载中断或网站不可达，请检查网络和地址后重试。") from None


async def platform_video(video, target, progress):
    resolver = platforms.douyin if video.site == "抖音" else platforms.bilibili
    try:
        result = await resolver(video, fetch)
        if result.choices:
            return {"choices": result.choices}
        last = None
        for link in result.urls[:5]:
            try:
                await fetch(link, result.headers, target=target, progress=progress)
                return {"name": result.title, "platform": video.site}
            except TransferError as exc:
                last = exc
        raise last or TransferError("没有可用的播放地址。")
    except TransferError as exc:
        raise ValueError(f"{video.site} · {exc}") from None
    except (AttributeError, KeyError, TypeError, OverflowError):
        raise ValueError(f"{video.site}返回的播放信息格式异常，请更新链接或导入本地文件。") from None


async def download(value, target, progress=None):
    try:
        async with asyncio.timeout(900):
            return await fetch(platforms.share_url(value), target=target, entry=True, progress=progress)
    except TimeoutError:
        raise ValueError("视频下载超时，请检查网络或导入本地文件。") from None


async def receive_file(request, target, field, allowed=()):
    if request.content_type != "multipart/form-data":
        raise ValueError("请使用 multipart/form-data 提交文件。")
    if (request.content_length or 0) > MAX_INPUT_BYTES + 2 * 1024 ** 2:
        raise ValueError("文件超过 1 GiB，请分段导入。")
    fields = {}
    parts = await request.multipart()
    async for part in parts:
        name = getattr(part, "name", None)
        if name not in (field, *allowed) or name in fields:
            raise ValueError("文件或参数重复、无效。")
        size = 0
        if name == field:
            with target.open("wb") as file:
                while block := await part.read_chunk(CHUNK):
                    size += len(block)
                    if size > MAX_INPUT_BYTES:
                        raise ValueError("文件超过 1 GiB，请分段导入。")
                    file.write(block)
            fields[field] = size
        else:
            content = bytearray()
            while block := await part.read_chunk(8192):
                content.extend(block)
                if len(content) > (1024 ** 2 if name == "text" else 4096):
                    raise ValueError("名称或录音原文过长。")
            fields[name] = content.decode("utf-8")
    if not fields.pop(field, 0):
        raise ValueError("没有收到文件。")
    return fields
