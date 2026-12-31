// 只读取当前视口中的作品，不请求接口或翻动页面。
(() => {
    if (location.origin !== 'https://www.douyin.com') return null;
    const path = location.pathname;
    const page = /^\/(?:jingxuan\/)?search\//.test(path) ? 'search'
        : path === '/' || path === '/jingxuan' || path === '/jingxuan/' ? 'feed'
        : /^\/(?:jingxuan\/)?video\/\d+\/?$/.test(path) ? 'detail' : null;
    if (!page) return null;
    const visible = node => {
        const r = node.getBoundingClientRect();
        const l = Math.max(0, r.left), t = Math.max(0, r.top);
        const w = Math.min(innerWidth, r.right) - l, h = Math.min(innerHeight, r.bottom) - t;
        if (w < 3 || h < 3 || getComputedStyle(node).visibility !== 'visible') return false;
        return [0.25, 0.5, 0.75].some(p => {
            const above = document.elementFromPoint(l + w * p, t + h * 0.5);
            return above && (node.contains(above) || above.contains(node));
        });
    };
    const intersects = node => {
        const r = node.getBoundingClientRect();
        return r.right > 0 && r.left < innerWidth && r.bottom > 0 && r.top < innerHeight
            && r.width > 0 && r.height > 0 && node.checkVisibility({opacityProperty:true,visibilityProperty:true});
    };
    const title = node => (node?.innerText || '').split('\n')
        .map(t => t.trim()).filter(t => t.length > 2 && !/^(@|[\d:.万亿+]+$)/.test(t))
        .sort((a,b) => b.length - a.length)[0]?.slice(0,200) || '';
    const videoId = u => {
        if (u.origin !== location.origin) return null;
        const id = u.pathname.match(/^\/(?:jingxuan\/)?video\/([1-9]\d{0,19})\/?$/)?.[1]
            || u.searchParams.get('modal_id');
        return /^[1-9]\d{0,19}$/.test(id || '') ? id : null;
    };
    const rows = [];
    const seen = new Set();
    function add(id, text, derived = false, meta = {}) {
        if (rows.length === 16 || !id && !text) return;
        const key = id || text;
        if (seen.has(key)) return;
        seen.add(key);
        rows.push({id, text, derived, ...meta});
    }
    const caption = '[data-e2e="video-desc"],[data-e2e="feed-video-desc"],[data-e2e="video-title"],[data-e2e="search-card-video-caption"],[data-e2e="search-card-desc"],h1';
    const metadata = node => {
        const lines = (node?.innerText || '').split('\n').map(t => t.trim()).filter(Boolean);
        const author = lines.find(t => t.startsWith('@'))?.slice(1).split('·')[0].trim().slice(0,60);
        const rating = lines.find(t => /^\d+(?:\.\d+)?[万亿]?$/.test(t));
        const likes = rating ? Math.round(parseFloat(rating) * (rating.endsWith('万') ? 1e4 : rating.endsWith('亿') ? 1e8 : 1)) : undefined;
        const date = lines.at(-1)?.split('·').at(-1).trim() || '';
        const relative = date.match(/^(\d+)(分钟|小时|天)前$/);
        const day = date.match(/^(?:(\d{4})年)?(\d{1,2})月(\d{1,2})日$/);
        let published;
        if (relative) {
            const factor = {分钟:60,小时:3600,天:86400}[relative[2]];
            published = Math.floor(Date.now()/1000) - Number(relative[1]) * factor;
        } else if (day) {
            const dt = new Date(Number(day[1] || new Date().getFullYear()), Number(day[2]) - 1, Number(day[3]));
            if (!day[1] && dt.getTime() > Date.now()) dt.setFullYear(dt.getFullYear() - 1);
            published = Math.floor(dt.getTime()/1000);
        }
        return {author, likes, published};
    };
    const active = videoId(new URL(location.href));
    const grid = /^\/jingxuan\/?$/.test(path) && !active;
    if (page !== 'search' && !grid || active) {
        // 播放器的字幕层会覆盖描述，按屏幕内的当前播放器定位，排除已滑过的卡片。
        const player = [...document.querySelectorAll('video')].filter(intersects)
            .sort((a,b) => Number(a.paused) - Number(b.paused)
                || b.clientWidth * b.clientHeight - a.clientWidth * a.clientHeight)[0];
        const card = player?.closest('[data-e2e="feed-active-video"]')
            || [...document.querySelectorAll('[data-e2e="feed-active-video"]')].find(intersects);
        const scope = card || document;
        if (page === 'feed' && [...scope.querySelectorAll('span,div')].some(node =>
            node.childElementCount === 0 && node.textContent.trim() === '广告' && intersects(node))) {
            return {page, ad: true, rows: []};
        }
        const captions = [...scope.querySelectorAll(caption)];
        const heading = captions.find(node => visible(node) && title(node))
            || [...document.querySelectorAll(caption)].find(node => visible(node) && title(node))
            || (card && captions.find(node => intersects(node) && title(node)));
        const text = title(heading);
        const item = heading?.closest('[data-e2e-vid]') || player?.closest('[data-e2e-vid]')
            || card?.closest('[data-e2e-vid]') || (card && [...card.querySelectorAll('[data-e2e-vid]')].find(intersects));
        const vid = item && intersects(item) ? item.getAttribute('data-e2e-vid') : null;
        const id = active || (/^[1-9]\d{15,19}$/.test(vid || '') ? vid : null);
        if (text || id) add(id, text, Boolean(id && !active));
    }
    for (const link of document.querySelectorAll('a[href*="/video/"],a[href*="modal_id="]')) {
        if (!visible(link)) continue;
        let id;
        try { id = videoId(new URL(link.href)); } catch { continue; }
        if (!id) continue;
        const card = link.closest('article,li,[data-e2e="search-card-container"]');
        const text = title(link) || title(card?.querySelector(caption)) || title(card);
        if (page === 'feed' && rows.length && !active && !rows[0].id && text && rows[0].text === text) rows.length = 0;
        add(id, text, false, page === 'search' ? metadata(card || link) : {});
    }
    if (grid && !rows.length) {
        // 精选网格的封面有标题和时长，但不一定提供作品链接。
        for (const duration of document.querySelectorAll('span,div,time')) {
            if (duration.childElementCount || !/^(?:\d+:)?\d{1,2}:\d{2}$/.test(duration.textContent.trim())
                || !intersects(duration)) continue;
            let area = duration.parentElement;
            while (area && area.clientWidth < innerWidth * 0.9 && area.clientHeight < innerHeight) {
                const cover = area.querySelector('img[alt]');
                if (cover && cover.clientWidth >= 120 && intersects(cover) && visible(area)) {
                    const label = cover.alt.trim();
                    if (label) {
                        add(null, label.slice(0,200));
                        break;
                    }
                }
                area = area.parentElement;
            }
        }
    }
    if (page === 'search' && !rows.length) {
        const cards = document.querySelectorAll('[data-e2e="search-card-container"],[data-e2e="search-card-video-caption"],[data-e2e="search-card-desc"]');
        for (const card of cards) {
            if (visible(card)) add(null, title(card.querySelector(caption)) || title(card));
        }
    }
    return {page, rows};
})()
