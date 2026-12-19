(async function run(input) {
  "use strict";
  const data = JSON.parse(input);
  const tests = [], logs = [], pending = [];
  const env = new Map(Object.entries(data.environment));
  const str = x => typeof x === 'string' ? x : JSON.stringify(x) ?? String(x);
  const log = (...values) => {
    if (logs.length < 128) logs.push(values.map(str).join(' ').slice(0, 2048));
  };
  const console = {log, info:log, debug:log, warn:log, error:log};
  const check = (ok, label = '断言不成立') => { if (!ok) throw new Error(label); };
  const environment = {
    get: k => env.get(String(k)), has: k => env.has(String(k)),
    set(k,v) {
      k = String(k); v = String(v);
      check(k && !/[\r\n=]/.test(k) && !/[\r\n]/.test(v), '环境变量必须为单行');
      env.set(k,v);
    },
    unset: k => env.delete(String(k)), clear: () => env.clear(),
    toObject: () => Object.fromEntries(env),
    replaceIn: s => String(s).replace(/\{\{([^{}]+)\}\}/g,(m,k)=>env.get(k) ?? m)
  };
  function headers(text) {
    const list = text.split(/\r?\n/).filter(l => l.includes(':')).map(line => {
      const i = line.indexOf(':');
      return {key:line.slice(0,i).trim(),value:line.slice(i+1).trim()};
    });
    const find = k => list.findIndex(p=>p.key.toLowerCase()===String(k).toLowerCase());
    return {
      get: k => list[find(k)]?.value,
      has: k => find(k) !== -1,
      remove(k) { for(let i; (i=find(k)) >= 0;) list.splice(i,1); },
      add(h) {
        check(h && h.key && !/[\r\n:]/.test(h.key) && !/[\r\n]/.test(h.value), '请求头格式无效');
        list.push({key:String(h.key),value:String(h.value)});
      },
      upsert(h) { this.remove(h.key);this.add(h); },
      set(k,v) { this.upsert({key:k,value:v}); },
      all: () => list.map(x=>({...x})),
      toObject: () => Object.fromEntries(list.map(p=>[p.key,p.value])),
      toString: () => list.map(v=>v.key+': '+v.value).join('\n')
    };
  }
  function expect(initial, label='') {
    let v=initial, negative=false, deep=false;
    const chain={};
    for (const key of ['to','be','have','and','is','that','with']) chain[key]=chain;
    const test=(ok, msg)=>{
      check(negative ? !ok : ok, label || (negative?'not ':'')+msg);
      negative=false;
      return chain;
    };
    Object.defineProperties(chain,{
      not:{get(){ negative=!negative;return chain; }},
      deep:{get(){ deep=true;return chain; }},
      ok:{get(){return test(!!v,'期望真值')}},
      true:{get(){return test(v===true,'期望 true')}},
      false:{get(){return test(v===false,'期望 false')}},
      null:{get(){return test(v===null,'期望 null')}},
      exist:{get(){return test(v!=null,'期望值存在')}},
      empty:{get(){return test((v?.length??Object.keys(v??{}).length)===0,'期望为空')}}
    });
    const eq=(a,b)=> a===b || (deep && a && b && typeof a==='object' && typeof b==='object' &&
      Array.isArray(a)===Array.isArray(b) && Object.keys(a).length===Object.keys(b).length &&
      Object.keys(a).every(k=>Object.hasOwn(b,k)&&eq(a[k],b[k])));
    chain.equal=chain.equals=chain.eq=x=>test(eq(v,x),'值不相等');
    chain.eql=x=>chain.deep.equal(x);
    chain.above=chain.greaterThan=x=>test(v>x,'数值未超过下限');
    chain.below=chain.lessThan=x=>test(v<x,'数值未低于上限');
    chain.within=(a,b)=>test(v>=a&&v<=b,'数值超出范围');
    chain.oneOf=xs=>test(xs.includes(v),'不在预期范围');
    chain.a=chain.an=t=>test((Array.isArray(v)?'array':typeof v)===t,'类型不符');
    chain.match=r=>test(r.test(v),'正则不匹配');
    chain.include=chain.contain=x=>test(v?.includes?.(x),'缺少预期内容');
    chain.lengthOf=n=>test(v?.length===n,'长度不符');
    chain.property=function(k,x){
      test(v!=null && Object.hasOwn(v,k) && (arguments.length===1||eq(v[k],x)),'字段不符 '+k);
      v=v?.[k]; return chain;
    };
    return chain;
  }
  const body = {raw:data.request.body, update(value){this.raw=typeof value==='string'?value:JSON.stringify(value)}};
  const request = {...data.request,headers:headers(data.request.headers),body};
  const r = data.response;
  const response = !r ? undefined : {
    code:r.status,status:r.status,responseTime:r.elapsed,headers:headers(r.headers),
    text:()=>r.body,json:()=>JSON.parse(r.body),
    to:{have:{status:n=>expect(r.status).equal(n),header:k=>check(response.headers.has(k),'未找到响应头 '+k)}}
  };
  function test(name,fn){
    const report={name:String(name).slice(0,256),ok:false,reason:''};
    tests.push(report);
    try{
      const out=fn();
      if (out && typeof out.then==='function') {
        pending.push(Promise.resolve(out).then(()=>{report.ok=true},e=>{report.reason=String(e).slice(0,512)}));
      } else report.ok=true;
    } catch(e){report.reason=String(e).slice(0,512)}
  }
  const pm={test,expect,request,response,environment,variables:environment};
  const AsyncFunction=Object.getPrototypeOf(async function(){}).constructor;
  await new AsyncFunction("pm","request","response","env","console","assert","test","expect",
    '"use strict";\n'+data.code)(pm,request,response,environment,console,check,test,expect);
  await Promise.all(pending);
  return JSON.stringify({environment:environment.toObject(),logs,tests,request:{
    method:request.method,url:String(request.url),headers:request.headers.toString(),
    body:typeof request.body==='string'?request.body:request.body.raw
  }});
})(__gxInput)
