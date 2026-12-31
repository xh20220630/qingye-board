// 搜索词通过 JSON 字符串传入。只操作官网可见控件，每个步骤最多点击一次。
((step, keyword = 'AI') => {
    if (location.origin !== 'https://www.douyin.com') return 'manual';
    const visible = node => {
        const r = node.getBoundingClientRect();
        const top = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
        return r.width > 0 && r.height > 0 && node.contains(top)
            && node.checkVisibility({opacityProperty:true, visibilityProperty:true});
    };
    const path = location.pathname;
    if (step === 'feed') {
        if (path === '/') return 'selected';
        if (!/^\/jingxuan\/?$/.test(path)) return 'wait';
        const link = [...document.querySelectorAll('a[href]')].find(el => el.origin === location.origin
            && el.pathname === '/' && el.innerText.trim() === '推荐' && visible(el));
        if (!link) return 'wait';
        link.click();
        return 'selected';
    }
    if (step === 'submit') {
        if (!/^\/(?:jingxuan\/?)?$/.test(path)) return 'manual';
        const inputs = [...document.querySelectorAll('input[type="text"],input[type="search"],input:not([type])')]
            .filter(el => visible(el) && /搜索/.test(el.placeholder || el.getAttribute('aria-label') || ''));
        const buttons = [...document.querySelectorAll('button,[role="button"]')]
            .filter(el => visible(el) && el.innerText.trim() === '搜索');
        if (!inputs.length || !buttons.length) return 'wait';
        if (inputs.length !== 1 || buttons.length !== 1) return 'manual';
        const [input] = inputs, [button] = buttons;
        if (input.disabled || input.readOnly || input.value && input.value !== keyword || button.disabled) return 'manual';
        input.focus();
        input.setRangeText(keyword, 0, input.value.length, 'end');
        input.dispatchEvent(new Event('input', {bubbles:true}));
        if (input.value !== keyword || !visible(button)) return 'manual';
        button.click();
        return 'submitted';
    }
    if (/^\/(?:jingxuan\/?)?$/.test(path)) return 'wait';
    const match = path.match(/^\/(?:jingxuan\/)?search\/([^/]+)\/?$/);
    if (!match || decodeURIComponent(match[1]).toLowerCase() !== keyword.toLowerCase()) return 'manual';
    const type = new URL(location.href).searchParams.get('type');
    if (type === 'video') return 'selected';
    if (step === 'ready') return 'wait';
    if (type && type !== 'general') return 'manual';
    // 筛选词也有「视频」。只选择与「综合」「用户」并列的分类。
    const labels = [...document.querySelectorAll('[role="tab"],a,button,div,span')]
        .filter(el => !el.childElementCount && /^(综合|视频|用户)$/.test(el.textContent.trim()) && visible(el))
        .map(el => ({el, name: el.textContent.trim(), rect: el.getBoundingClientRect()}));
    const tabs = labels.filter(({name, rect}) => name === '视频'
        && labels.some(t => t.name === '综合' && t.rect.right <= rect.left && Math.abs(t.rect.top - rect.top) < 10)
        && labels.some(t => t.name === '用户' && t.rect.left >= rect.right && Math.abs(t.rect.top - rect.top) < 10));
    if (!tabs.length) return 'wait';
    if (tabs.length !== 1) return 'manual';
    tabs[0].el.click();
    return 'selected';
})
