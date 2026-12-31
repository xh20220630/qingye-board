import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { runInNewContext } from 'node:vm';

const search = readFileSync(new URL('../src/webview/search.js', import.meta.url), 'utf8');
const read = readFileSync(new URL('../src/webview/visible.js', import.meta.url), 'utf8');
const advance = readFileSync(new URL('../src/webview/advance.js', import.meta.url), 'utf8');

test('续载定位同一个搜索词的视频列表，保留重叠并等待官网延长列表', () => {
    const location = new URL('https://www.douyin.com/search/AI?type=video');
    const scroller = {
        clientHeight: 600, scrollHeight: 1200, scrollTop: 0,
        scrollTo({top}) { this.scrollTop = top; },
    };
    const card = {
        parentElement: scroller,
        getBoundingClientRect: () => ({top:50, left:50, bottom:250, right:350, width:300, height:200}),
        checkVisibility: () => true,
    };
    const document = {querySelectorAll: () => [card]};
    const next = runInNewContext(advance, {
        document, location, URL, innerHeight: 750, innerWidth: 1080,
        getComputedStyle: () => ({overflowY:'auto'}),
    });
    assert.equal(next('other', 1), 'invalid');
    assert.equal(scroller.scrollTop, 0);
    assert.equal(next('AI', 1), 'moved');
    assert.equal(scroller.scrollTop, 450);
    assert.equal(next('AI', 2), 'growing');
    assert.equal(scroller.scrollTop, 600);
    assert.equal(next('AI', 2), 'edge');
    scroller.scrollHeight = 1350;
    assert.equal(next('AI', 2), 'growing');
    assert.equal(scroller.scrollTop, 750);
    scroller.scrollHeight = 2500;
    assert.equal(next('AI', 2), 'moved');
    assert.equal(scroller.scrollTop, 900);
    location.search = '?type=general';
    assert.equal(next('AI', 3), 'invalid');
    location.hostname = 'example.org';
    assert.equal(next('', 1), 'invalid');
    assert.equal(scroller.scrollTop, 900);
});

test('推荐续载只操作当前播放器的下一条，搜索页和详情页不点击', () => {
    let clicks = 0;
    const location = new URL('https://www.douyin.com/');
    const node = {
        getBoundingClientRect: () => ({top:0, left:0, bottom:300, right:500, width:500, height:300}),
        checkVisibility: () => true,
        click: () => clicks++,
    };
    const document = {querySelectorAll: () => [node]};
    const next = runInNewContext(advance, {document, location, URL, innerWidth: 900, innerHeight: 600});
    assert.equal(next('', 1), 'player');
    location.pathname = '/video/456';
    assert.equal(next('', 2), 'invalid');
    location.pathname = '/search/AI';
    assert.equal(next('', 3), 'invalid');
    assert.equal(clicks, 1);
});

function site(path) {
    const location = new URL(path, 'https://www.douyin.com');
    const nodes = [];
    let clicked;
    function label(text, left, top) {
        const node = {
            textContent: text,
            getBoundingClientRect: () => ({left, right: left + 40, top, width: 40, height: 20}),
            checkVisibility: () => true,
            contains: other => node === other,
            click: () => { clicked = node; },
        };
        nodes.push(node);
        return node;
    }
    const document = {
        querySelectorAll: () => nodes,
        elementFromPoint: (x, y) => nodes.find(n => {
            const r = n.getBoundingClientRect();
            return r.left + 20 === x && r.top + 10 === y;
        }),
    };
    const context = {document, location, URL};
    return {
        label,
        clicked: () => clicked,
        videos: () => runInNewContext(search, context)('videos'),
        read: () => runInNewContext(read, context),
    };
}

test('同名筛选词在前时只选择分类栏里的视频', () => {
    const page = site('/jingxuan/search/AI?type=general');
    page.label('视频', 180, 130);
    page.label('综合', 0, 70);
    const tab = page.label('视频', 100, 70);
    page.label('用户', 200, 70);
    assert.equal(page.videos(), 'selected');
    assert.equal(page.clicked(), tab);
});

test('分类缺失、用户已换词或已在视频页时不点击', () => {
    for (const [path, outcome] of [
        ['/search/AI', 'wait'],
        ['/search/other?type=general', 'manual'],
        ['/jingxuan/search/AI?type=video', 'selected'],
        ['https://example.org/search/AI', 'manual'],
    ]) {
        const page = site(path);
        page.label('视频', 120, 120);
        assert.equal(page.videos(), outcome);
        assert.equal(page.clicked(), undefined);
    }
});

test('两个官网搜索入口都能读取，其他域名和非作品页不读取', () => {
    for (const path of ['/search/AI', '/jingxuan/search/AI?type=video']) {
        const result = site(path).read();
        assert.equal(result.page, 'search');
        assert.equal(result.rows.length, 0);
    }
    assert.equal(site('https://example.org/search/AI').read(), null);
    assert.equal(site('/user/self').read(), null);
});
const account = readFileSync(new URL('../src/webview/account.js', import.meta.url), 'utf8');

function identity(path, ...labels) {
    const nodes = labels.map(text => ({
        childElementCount: 0,
        innerText: text,
        textContent: text,
        getBoundingClientRect: () => ({top: 20, left: 0, width: 80, height: 20, bottom: 40, right: 80}),
        checkVisibility: () => true,
    }));
    const document = {
        title: '',
        querySelectorAll: selector => selector.includes('iframe') || selector === 'a[href]' ? [] : nodes,
    };
    const location = new URL(path, 'https://www.douyin.com');
    return runInNewContext(account, {document, location, innerWidth: 800, innerHeight: 600})('status');
}

test('只识别本人资料页的公开抖音号', () => {
    assert.equal(identity('/user/self', '抖音号：test.person_1'), 'id:test.person_1');
    assert.equal(identity('/user/other', '抖音号：someone_else'), 'wait');
    assert.equal(identity('/user/self', '未设置抖音号'), 'profile');
    assert.equal(identity('/search/test', '抖音号：example'), 'wait');
});

test('登录和安全验证优先于已显示的资料', () => {
    assert.equal(identity('/user/self', '登录', '抖音号：test'), 'login');
    assert.equal(identity('/user/self', '安全验证', '登录', '抖音号：test'), 'verify');
});
