'use strict'
const get = id => document.getElementById(id)
const counts = {
  install: [153,172,187,245,159,136,144,230,267,203,274,309,184,237],
  faq: [74,67,72,99,84,69,77,138,102,119,143,132,95,115]
}
const domains = ['example.org','example.com','example.net']
const points = Object.keys(counts)
const hits = {install:0,faq:0}
let point = ''
const lang = get('language')
lang.value = navigator.language.startsWith('zh') ? 'zh-CN' : 'en'
try {lang.value = localStorage.getItem('demo.language') === 'zh-CN' ? 'zh-CN' :
  localStorage.getItem('demo.language') === 'en' ? 'en' : lang.value} catch {}
const zh = () => lang.value === 'zh-CN'
const sum = values => values.reduce((a,b)=>a+b,0)
function summary() {
  const names = point ? [point] : points
  const series = counts.faq.map((_,i)=>sum(names.map(k=>counts[k][i]+(i===13?hits[k]:0))))
  const views = sum(series)
  return {series,views,visitors:Math.round((views-sum(names.map(k=>hits[k])))*.76),
    active:point ? (point==='faq'?7:16) : 23,peak:point ? (point==='faq'?34:67) : 92,time:Date.now()}
}
function draw() {
  const stats = summary()
  const num = n => n.toLocaleString(lang.value)
  for (const [id,val] of Object.entries({pv:stats.views,uv:stats.visitors,active:stats.active,peak:stats.peak})) get(id).textContent=num(val)
  const bars = get('plot')
  bars.replaceChildren()
  stats.series.forEach((n,i)=>{
    const day = new Date(Date.now()-(13-i)*86400000).toISOString().slice(5,10)
    const b=document.createElement('button')
    b.style.height = (100*n/Math.max(...stats.series))+'%'
    b.title=day+' · '+num(n)+' PV'
    b.setAttribute('aria-label',b.title)
    b.onfocus=b.onmouseenter=b.onclick=()=>{get('read').textContent=b.title}
    bars.append(b)
    if(i===13)b.onclick()
  })
  const entries = (point?[point]:points).map(k=>{
    const base=sum(counts[k])
    const first=Math.round(base*(k==='faq'?.23:.56))
    const second=Math.round(base*.21)
    const third=Math.round(base*.12)
    return [first+hits[k],second,third,base-first-second-third]
  })
  const sources=get('sources')
  sources.replaceChildren()
  ;[...domains,zh()?'未提供来源':'No referrer'].forEach((d,i)=>{
    const n=sum(entries.map(row=>row[i]))
    const line=document.createElement('div')
    line.className='line'
    line.textContent=d
    const amount=document.createElement('b')
    amount.textContent=num(n)
    line.append(amount)
    const meter=document.createElement('meter')
    meter.max=stats.views
    meter.value=n
    meter.setAttribute('aria-label',d)
    sources.append(line,meter)
  })
}
function render() {
  document.documentElement.lang=lang.value
  document.querySelectorAll('[data-zh]').forEach(e=>{
    e.dataset.en ??= e.textContent
    e.textContent=zh()?e.dataset.zh:e.dataset.en
  })
  get('start').href='https://github.com/W-World-Labs/counting-rust'+(zh()?'/blob/main/README.zh-CN.md':'')
  for(const b of document.querySelectorAll('[data-point]')) b.setAttribute('aria-pressed',String(b.dataset.point===point))
  get('notice').textContent=''
  draw()
  countingTools(get('tools'),{demo:true,tag:'manual',point,points:points.map(k=>[k,0,1]),publicReport:true,snapshot:summary})
}
lang.onchange=()=>{
  try{localStorage.setItem('demo.language',lang.value)}catch{}
  render()
}
get('filters').onclick=e=>{
  if(e.target.dataset.point===undefined)return
  point=e.target.dataset.point
  render()
}
get('simulate').onclick=()=>{
  const k=point||'install'
  hits[k]++
  draw()
  get('notice').textContent=k+' · example.org · +1 PV · '+(zh()?'模拟访问共 ':'Simulated views ')+hits[k]
}
render()
