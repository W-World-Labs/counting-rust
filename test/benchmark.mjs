import http from 'node:http'
import assert from 'node:assert/strict'
const [port,c,n,w,route]=process.argv.slice(2)
const agent=new http.Agent({keepAlive:true,maxSockets:+c})
const rows=[]
const path=route==='home'?'/':'/a/benchmark.gif'
function send(){
 const start=performance.now()
 return new Promise((ok,bad)=>{
 http.get({agent,host:'127.0.0.1',port,path,headers:{Host:'stats.example.org',Referer:'https://example.org/demo','User-Agent':'CountingBenchmark/1.0'}},r=>{
 const chunks=[]
 r.on('data',b=>chunks.push(b))
 r.on('error',bad)
 r.on('end',()=>{
 const elapsed=performance.now()-start
 const body=Buffer.concat(chunks)
 const id=r.headers['x-counting-id']
 assert.equal(r.statusCode,200)
 assert(id && !r.headers['x-request-lost'])
 assert(route==='home'?body.includes('id="curtain"'):body.subarray(0,6).toString()==='GIF89a')
 const timings=Object.fromEntries(r.headers['server-timing'].split(', ').map(t=>t.split(';dur=')))
 rows.push([id,elapsed,+timings.full,+timings.ledgercommit,+(timings.redis||0),body.length])
 ok()
 })
 }).on('error',bad).setTimeout(15000,function(){this.destroy(Error('timeout'))})
 })
}
async function batch(size){
 let next=0
 await Promise.all(Array.from({length:+c},async()=>{while(next++<size)await send()}))
}
await batch(+w)
const begin=performance.now()
await batch(+n)
const ms=performance.now()-begin
agent.destroy()
console.log(JSON.stringify({rows,ms,path}))
