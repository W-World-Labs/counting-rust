import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import {runInNewContext} from 'node:vm'

const page=readFileSync(new URL('../src/web/performance.html',import.meta.url),'utf8')
const source=page.slice(page.indexOf('function diagnose('),page.indexOf('const slowShare='))
const diagnose=runInNewContext(source+';diagnose',{sum:a=>a.reduce((x,y)=>x+y,0)})
const hist=Array(16).fill(0)
for(const bucket of [0,4,5,6,7,8,9,10,11,12,13,15])hist[bucket]+=2
const phases={total:[9,5,28,60,60,24],geo:[3,2,8,10,10,24],render:[5,3,4,7,7,24],
  city:[10,2,30,30,30,3],full:[90,1,111,111,111,24]}
const keys=Object.keys(phases)
const p={hist,n:24,phases}
for(const [limit,count] of [[1,20],[4,16],[16,12],[64,8],[256,4]]){
 const d=diagnose(p,limit,keys)
 assert.equal(d.slow,count)
 assert.equal(d.ranked[0][0],'render')
 assert.equal(d.ranked[0][1],120)
 assert.equal(d.tail,'geo')
 assert.equal(d.gap,6)
}
assert.equal(diagnose({...p,n:2},4,keys),null)
assert.equal(diagnose({...p,hist:[]},4,keys),null)
assert.equal(diagnose({...p,phases:{}},4,keys),null)
assert.equal(diagnose(p,4,['city']).tail,undefined)
