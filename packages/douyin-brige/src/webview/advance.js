// 每次续载重新核对账号后回到官网。列表按实际视口定位，首尾留出重叠以免漏掉半张卡片。
((keyword, page) => {
    if (location.origin !== 'https://www.douyin.com' || !Number.isSafeInteger(page) || page < 1) return 'invalid';
    const path = location.pathname;
    if (keyword) {
        const match = path.match(/^\/(?:jingxuan\/)?search\/([^/]+)\/?$/);
        if (!match || decodeURIComponent(match[1]).toLowerCase() !== keyword.toLowerCase()
            || new URL(location.href).searchParams.get('type') !== 'video') return 'invalid';
    } else if (!/^\/(?:jingxuan\/?)?$/.test(path)) return 'invalid';
    const visible = el => {
        const r = el.getBoundingClientRect();
        return r.width && r.height && r.top < innerHeight && r.bottom > 0 && r.left < innerWidth && r.right > 0
            && el.checkVisibility({opacityProperty:true, visibilityProperty:true});
    };
    const find = selector => [...document.querySelectorAll(selector)].find(visible);
    if (!keyword) {
        const player = find('[data-e2e="feed-active-video"],video');
        if (player) {
            const next = find('[data-e2e="feed-next-video"],button[aria-label="下一个视频"],button[title="下一个视频"]');
            if (next && !next.disabled) next.click();
            else player.dispatchEvent(new WheelEvent('wheel', {deltaY: innerHeight, bubbles: true, cancelable: true}));
            return 'player';
        }
    }
    const card = find('[data-e2e="search-card-container"]')
        || find('a[href*="/video/"],a[href*="modal_id="]')
        || (!keyword && find('img[alt]'));
    if (!card) return 'wait';
    let scroller = card.parentElement;
    while (scroller && scroller !== document.scrollingElement) {
        if (/(auto|scroll)/.test(getComputedStyle(scroller).overflowY)
            && scroller.scrollHeight > scroller.clientHeight) break;
        scroller = scroller.parentElement;
    }
    scroller ||= document.scrollingElement;
    if (!scroller?.clientHeight) return 'wait';
    const target = Math.floor(page * Math.min(innerHeight, scroller.clientHeight) * 0.75);
    const top = Math.min(target, scroller.scrollHeight - scroller.clientHeight);
    if (Math.abs(scroller.scrollTop - top) > 1) {
        scroller.scrollTo({top, behavior: 'instant'});
        if (top < target) return 'growing';
    }
    return top >= target ? 'moved' : 'edge';
})
