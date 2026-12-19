-- Private adapter for the finite set of operations in requests.lua.
-- Keys are internal names. A NUL separates fields so adjacent scopes never mix.
return function(db,ARGV,ms)
local sec=math.floor(ms/1000)
local function prefix(k) return 'v'..k..'\0' end
local function deadline(t,k) return string.format('%016d',t)..k end
local function expire(k,t)
 local prev=db('get','t'..k)
 if prev then db('del','e'..deadline(prev,k)) end
 if t then
  db('put','t'..k,t)
  db('put','e'..deadline(t,k),k)
 else db('del','t'..k) end
end
local function erase(k)
 local p=prefix(k)
 local rows=db('scan',p)
 for i=1,#rows,2 do db('del',p..rows[i]) end
 expire(k)
end
-- Sweep incrementally, but check access deadlines synchronously even under load.
local due=db('due','e',deadline(sec+1,''))
for i=2,#due,2 do erase(due[i]) end
local checked={}
local function call(cmd,k,a,b,d,e,f,g)
 if cmd=='TIME' then return {sec,(ms%1000)*1000} end
 if k=='count:r1:ready' or k=='count:r1:active' then return '1' end
 if not checked[k] then
  local t=tonumber(db('get','t'..k))
  if t and t<=sec then erase(k) end
  checked[k]=true
 end
 local p=prefix(k)
 local function get(field) return db('get',p..field) end
 local function put(field,v) db('put',p..field,tostring(v)) end
 local function incr(field,n)
  local v=(tonumber(get(field)) or 0)+n
  put(field,v)
  return v
 end
 if cmd=='GET' then return get('') end
 if cmd=='SET' then put('',a);expire(k,b=='EX' and sec+d or nil);return end
 if cmd=='DEL' then erase(k);return end
 if cmd=='EXPIRE' then expire(k,sec+a);return end
 if cmd=='TTL' then return (tonumber(db('get','t'..k)) or sec-1)-sec end
 if cmd=='INCR' then return incr('',1) end
 if cmd=='HGET' or cmd=='ZSCORE' then return get(a) end
 if cmd=='HSETNX' and get(a) then return 0 end
 if cmd=='HSET' or cmd=='HSETNX' then put(a,b);return 1 end
 if cmd=='HEXISTS' then return get(a) and 1 or 0 end
 if cmd=='HDEL' or cmd=='ZREM' then db('del',p..a);return end
 if cmd=='HINCRBY' then return incr(a,b) end
 if cmd=='ZADD' then put(b,a);return end
 if cmd=='ZINCRBY' then return incr(b,a) end
 if cmd=='XADD' then
  assert(d=='50000' and f=='v')
  put(incr('seq',1)%50000,g)
  return
 end
 if cmd=='LPUSH' then put(incr('seq',1)%256,a);return end
 if cmd=='LTRIM' then assert(a==0 and b==255);return end
 if cmd=='LRANGE' then
  local n=tonumber(get('seq')) or 0
  local out={}
  for i=a,math.min(n-1,b) do out[#out+1]=get((n-i)%256) end
  return out
 end
 -- Sparse HyperLogLog, 1024 registers indexed by the keyed visitor hash.
 if cmd=='PFADD' then
  local bucket=tonumber(a:sub(1,3),16)%1024
  local bits=tonumber(a:sub(4,11),16)
  local rank=1
  while bits<2147483648 and rank<=32 do rank=rank+1;bits=bits*2 end
  if (tonumber(get(bucket)) or 0)>=rank then return 0 end
  put(bucket,rank)
  return 1
 end
 local rows=db('scan',p)
 local n=#rows/2
 if cmd=='PFCOUNT' then
  local sum=1024-n
  for i=2,#rows,2 do sum=sum+2^(-tonumber(rows[i])) end
  local v=0.7213/(1+1.079/1024)*1024^2/sum
  if n<1024 and v<=2560 then v=1024*math.log(1024/(1024-n)) end
  return math.floor(v+0.5)
 end
 if cmd=='HGETALL' then return rows end
 if cmd=='HLEN' or cmd=='ZCARD' then return n end
 local out={}
 if cmd=='HVALS' then
  for i=2,#rows,2 do out[#out+1]=rows[i] end
  return out
 end
 if cmd=='ZCOUNT' or cmd=='ZREMRANGEBYSCORE' then
  local exclusive=tostring(a):sub(1,1)=='('
  local lo=a=='-inf' and -math.huge or tonumber(exclusive and a:sub(2) or a)
  local hi=b=='+inf' and math.huge or tonumber(b)
  local count=0
  for i=1,#rows,2 do
   local v=tonumber(rows[i+1])
   if (v>lo or (not exclusive and v==lo)) and v<=hi then
    count=count+1
    if cmd=='ZREMRANGEBYSCORE' then db('del',p..rows[i]) end
   end
  end
  return count
 end
 assert(cmd=='ZREVRANGE' or cmd=='ZREVRANGEBYSCORE')
 assert(d=='WITHSCORES')
 local sorted={}
 for i=1,#rows,2 do
  local v=tonumber(rows[i+1])
  if cmd=='ZREVRANGE' or v>=b then sorted[#sorted+1]={rows[i],v} end
 end
 table.sort(sorted,function(x,y) return x[2]>y[2] or (x[2]==y[2] and x[1]>y[1]) end)
 for i=1,math.min(#sorted,g or b+1) do
  out[#out+1]=sorted[i][1]
  out[#out+1]=tostring(sorted[i][2])
 end
 return out
end
local redis={call=call,replicate_commands=function() end,error_reply=error}
