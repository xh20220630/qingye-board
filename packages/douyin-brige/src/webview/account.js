(action => {
    if (location.origin !== 'https://www.douyin.com') return 'wait';
    const visible = el => {
        const r = el.getBoundingClientRect();
        return r.width && r.height && r.bottom > 0 && r.right > 0 && r.top < innerHeight && r.left < innerWidth
            && el.checkVisibility({opacityProperty:true, visibilityProperty:true});
    };
    const elements = selector => [...document.querySelectorAll(selector)].filter(visible);
    const labels = elements('button,[role="button"],h1,h2,h3,span,div')
        .filter(el => el.childElementCount === 0 && el.textContent.length < 80);
    if (/安全验证|验证中心|验证码中间页/.test(document.title)
        || elements('iframe[src*="captcha"],iframe[src*="verify"],[role="dialog"] iframe').length
        || labels.some(el => /^(请完成下方验证|安全验证|请完成安全验证|请拖动滑块|请依次点击图中|拖动滑块完成拼图)/.test(el.innerText.trim()))) return 'verify';
    const login = labels.find(el => /^(登录|立即登录|登录抖音|登录后继续观看)$/.test(el.innerText.trim()));
    if (login || labels.some(el => /^(扫码登录|请使用抖音扫码登录|验证码登录|手机登录)$/.test(el.innerText.trim()))) {
        if (action === 'login' && login) {
            const r = login.getBoundingClientRect();
            if (login.contains(document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2))) login.click();
        }
        return 'login';
    }
    if (action === 'check') return 'ok';
    const path = location.pathname;
    if (/^\/user\//.test(path)) {
        if (!/^\/user\/self\/?$/.test(path) && !labels.some(el => /^(编辑资料|编辑个人资料|编辑主页)$/.test(el.innerText.trim()))) return 'wait';
        // 只使用本人资料页上标示的公开抖音号，不读取浏览器凭证或站点存储。
        for (const el of elements('span,div,p')) {
            if (el.childElementCount > 4 || el.textContent.length > 100) continue;
            const handle = el.innerText.trim().match(/^抖音号\s*[:：]\s*([a-zA-Z0-9_.-]{1,64})(?:\s|$|IP属地)/);
            if (handle) return 'id:' + handle[1];
        }
        return 'profile';
    }
    const self = elements('a[href]').find(el => el.pathname === '/user/self' && el.innerText.trim() === '我的');
    if (self) {
        if (action === 'profile') self.click();
        return 'home';
    }
    return 'wait';
})
