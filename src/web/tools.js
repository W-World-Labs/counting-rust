// Shared by the bundled console and the static tutorial. Never request an image
// while generating a snippet. The first request can create a public project.
function countingTools(root, {tag, point, points, publicReport, snapshot, demo = false}) {
  const en = document.documentElement.lang === 'en'
  const t = (zh, english) => en ? english : zh
  const find = id => root.querySelector('#' + id)
  const guide = 'https://github.com/W-World-Labs/counting-rust/blob/main/docs/' +
    (en ? 'INTEGRATIONS.md' : 'INTEGRATIONS.zh-CN.md')
  const chosen = root.dataset.scope === point ? find('kitPoint')?.value : point
  const previous = find('kitFormat')?.value
  root.dataset.scope = point
  root.setAttribute('translate', 'no')
  root.innerHTML = `
    <div class="kitFields">
      <label>${t('统计点','Point')}<select id="kitPoint"></select></label>
      <label>${t('格式','Format')}<select id="kitFormat">
        <option>HTML</option><option>Markdown</option><option value="image">${t('图片地址','Image URL')}</option>
        <option value="report">${t('报告地址','Report URL')}</option>
      </select></label>
    </div>
    <textarea id="kitCode" aria-label="${t('嵌入代码','Embed code')}" readonly rows="3" spellcheck="false"></textarea>
    <div class="kitRow">
      <button type="button" id="kitCopy">${t('复制代码','Copy code')}</button>
      ${publicReport ? '<button type="button" id="kitGithub">GitHub README</button><button type="button" id="kitShare">' + t('分享统计卡片','Share stats card') + '</button>' : ''}
      <a href="${guide}" target="_blank" rel="noopener noreferrer">${t('平台教程 ↗','Platform guides ↗')}</a>
    </div>
    <p id="kitStatus" role="status"></p>`
  const selector = find('kitPoint'), format = find('kitFormat'), code = find('kitCode')
  const status = find('kitStatus'), copy = find('kitCopy')
  selector.add(new Option(t('项目默认图片','Project image'), ''))
  for (const [name,,active] of points) {
    if (active) selector.add(new Option(name, name))
  }
  if (Array.from(selector.options).some(o => o.value === chosen)) selector.value = chosen
  if (previous) format.value = previous
  const origin = demo ? 'https://stats.example.org' : location.origin
  function generate() {
    const name = selector.value
    const url = origin + '/a/' + tag + (name ? '/' + name : '') + '.gif'
    const report = origin + '/r/' + tag + (name ? '?point=' + name : '')
    code.value = {HTML:'<img src="' + url + '" width="1" height="1" alt="">',
      Markdown:'![](' + url + ')', image:url, report}[format.value]
    copy.textContent = ['image','report'].includes(format.value) ? t('复制地址','Copy URL') : t('复制代码','Copy code')
    status.textContent = demo ? t('示例域名，请替换为自己的 HTTPS 域名。','Replace the example domain with your HTTPS host.') :
      location.protocol !== 'https:' ? t('当前为本地地址，上线前请换成 HTTPS 域名。','Use your public HTTPS host before publishing.') :
      t('嵌入后打开页面一次，再刷新对应报告。','Load the page once, then refresh its report.')
  }
  selector.onchange = format.onchange = generate
  generate()
  copy.onclick = async () => {
    try {
      await navigator.clipboard.writeText(code.value)
      status.textContent = t('已复制到剪贴板','Copied to clipboard')
    } catch {
      code.focus()
      code.select()
      status.textContent = t('已选中，请按 Ctrl+C 或 ⌘C 复制。','Selected. Press Ctrl+C or ⌘C to copy.')
    }
  }
  if (!publicReport) return
  find('kitGithub').onclick = () => githubCard(root, tag, selector.value, demo)
  // A card describes the report being viewed, never a point selected only in the generator.
  find('kitShare').onclick = () => {
    const data = snapshot()
    if (!data || ![data.views, data.visitors, data.peak, data.time].every(Number.isSafeInteger)) {
      status.textContent = t('暂无完整统计，请刷新后重试。','Stats unavailable. Refresh and try again.')
      return
    }
    const dialog = document.createElement('dialog')
    dialog.className = 'kitDialog'
    dialog.setAttribute('translate','no')
    dialog.setAttribute('aria-labelledby','cardHeading')
    dialog.innerHTML = `<h2 id="cardHeading">${t('公开统计快照','Public report snapshot')}</h2>
      <canvas width="1200" height="630"></canvas>
      <p>${t('当前报告的静态图片，仅包含汇总数据和项目名称。','A static image of the current report with its name and aggregate metrics.')}</p>
      <label for="cardCode">GitHub README · Markdown</label>
      <textarea id="cardCode" readonly rows="3" spellcheck="false"></textarea>
      <p>${t('把下载的 PNG 放在 README 同目录，再粘贴 Markdown。更新数据时需替换图片。','Place the downloaded PNG beside your README and paste the Markdown. Replace the image to refresh the stats.')}</p>
      <div class="kitRow"><button id="copyCard">${t('复制卡片链接','Copy card link')}</button>
      <button id="saveCard">${t('下载 PNG','Download PNG')}</button>
      <button id="sendCard" hidden>${t('分享图片','Share image')}</button>
      <button id="closeCard">${t('关闭','Close')}</button></div><p role="status"></p>`
    root.append(dialog)
    const c = dialog.querySelector('canvas'), ctx = c.getContext('2d')
    const title = tag + (point ? ' / ' + point : '')
    const values = [[t('累计访问','Page views'),data.views],[t('估算访客','Est. visitors'),data.visitors],[t('在线峰值','Peak active'),data.peak]]
    c.setAttribute('aria-label',title + ' · ' + values.map(v=>v.join(' ')).join(' · '))
    ctx.fillStyle = '#101114'
    ctx.fillRect(0,0,1200,630)
    const text = (s,x,y,size,color='#fafafa',width=1060) => {
      ctx.fillStyle = color
      ctx.font = '600 ' + size + 'px system-ui, sans-serif'
      ctx.fillText(s,x,y,width)
    }
    ctx.fillStyle = '#ff594f'
    for (const [i,h] of [28,49,38,18].entries()) {
      ctx.fillRect(74+i*15,98-h,9,h)
    }
    text('Counting',150,96,40)
    text(demo ? t('演示数据','DEMO DATA') : t('公开报告','PUBLIC REPORT'),903,93,25,'#ff857e')
    text(title,70,225,Math.max(26,Math.min(68,1700/title.length)))
    ctx.fillStyle = '#34363e'
    ctx.fillRect(70,285,1060,2)
    for (const [[label,value],x] of values.map((v,i)=>[v,70+365*i])) {
      text(label,x,365,29,'#b3b6c0')
      text(value.toLocaleString(en?'en-US':'zh-CN'),x,465,71,'#ffffff',330)
    }
    text(new Date(data.time).toISOString().slice(0,16).replace('T',' ')+' UTC',70,568,25,'#b3b6c0')
    text(t('访问统计快照','ANALYTICS SNAPSHOT'),790,568,25,'#ff857e')
    const save = find('saveCard'), send = find('sendCard')
    const filename = 'counting-' + tag + (point ? '-' + point : '') + '.png'
    const target = demo ? 'https://w-world-labs.github.io/counting-rust/' :
      origin + '/r/' + tag + (point ? '?point=' + point : '')
    const snippet = find('cardCode')
    snippet.value = '[![Counting · ' + title + '](./' + filename + ')](' + target + ')'
    find('copyCard').onclick = async () => {
      const message = dialog.querySelector('[role=status]')
      try {
        await navigator.clipboard.writeText(snippet.value)
        message.textContent = t('已复制 Markdown','Markdown copied')
      } catch {
        snippet.focus()
        snippet.select()
        message.textContent = t('请按 Ctrl+C 或 ⌘C 复制','Press Ctrl+C or ⌘C to copy')
      }
    }
    save.disabled = true
    let url
    dialog.onclose = () => {
      if (url) URL.revokeObjectURL(url)
      dialog.remove()
    }
    find('closeCard').onclick = () => dialog.close()
    dialog.showModal()
    c.toBlob(blob => {
      if (!dialog.open) return
      const message = dialog.querySelector('[role=status]')
      if (!blob) {
        message.textContent = t('生成失败，请重试。','Export failed. Please retry.')
        return
      }
      url = URL.createObjectURL(blob)
      save.disabled = false
      save.onclick = () => {
        const a = document.createElement('a')
        a.download = filename
        a.href = url
        a.click()
      }
      if (!navigator.share || !navigator.canShare || !window.File) return
      const files = [new File([blob],'counting.png',{type:'image/png'})]
      if (!navigator.canShare({files})) return
      send.hidden = false
      send.onclick = async () => {
        try { await navigator.share({files}) }
        catch (e) {
          if (e.name !== 'AbortError') message.textContent = t('请下载图片后分享。','Download the image to share it.')
        }
      }
    }, 'image/png')
  }
}

// A public SVG link, independent of the one-time PNG export.
function githubCard(root, project='', selected='', demo=false) {
  const en = document.documentElement.lang === 'en'
  const t = (cn, english) => en ? english : cn
  const dialog = document.createElement('dialog')
  dialog.className = 'kitDialog githubCard'
  dialog.setAttribute('translate','no')
  dialog.setAttribute('aria-labelledby','githubTitle')
  dialog.innerHTML = `<h2 id="githubTitle">${t('GitHub 动态卡片','GitHub README card')}</h2>
    <p>${t('在 README 展示仓库 Star、网站估算访客和浏览量。仅限公开项目。','Show Stars, estimated visitors and page views in your README. Public projects only.')}</p>
    <form><label>${t('GitHub 仓库','GitHub repository')}<input name="repo" required maxlength="170" placeholder="https://github.com/owner/repo" autocomplete="off"></label>
    <div class="kitFields">
    <label>${t('统计项目','Project')}<input name="project" required maxlength="64" placeholder="my-site"></label>
    <label>${t('统计点（可选）','Point (optional)')}<input name="point" maxlength="48" placeholder="docs"></label></div>
    <p>${t('GitHub 会缓存图片。Star 暂时不可用时显示 —。','GitHub may cache images. Unavailable Stars appear as —.')}</p>
    <div class="kitRow"><button class="accent" type="submit">${t('生成并复制 Markdown','Generate & copy Markdown')}</button>
    <button type="button">${t('关闭','Close')}</button></div></form>
    <p role="status"></p><textarea hidden rows="4" readonly aria-label="Markdown"></textarea><div class="preview"></div>`
  root.append(dialog)
  const form = dialog.querySelector('form')
  const fields = form.elements
  fields.project.value = project
  fields.point.value = selected
  const msg = dialog.querySelector('[role=status]')
  const code = dialog.querySelector('textarea')
  const preview = dialog.querySelector('.preview')
  dialog.onclose = () => dialog.remove()
  dialog.querySelector('[type=button]').onclick = () => dialog.close()
  form.oninput = () => {
    code.hidden = true
    code.value = msg.textContent = ''
    preview.replaceChildren()
  }
  form.onsubmit = async e => {
    e.preventDefault()
    form.oninput()
    const repo = fields.repo.value.trim().replace(/^https:\/\/github\.com\//i,'').replace(/\/$/,'').replace(/\.git$/i,'')
    const tag = fields.project.value.trim(), point = fields.point.value.trim()
    if (!/^[a-z0-9][a-z0-9-]{0,38}\/[a-z0-9_.-]{1,100}$/i.test(repo) || /-\/|\/\.{1,2}$/.test(repo)
        || !/^[a-z0-9_-]{1,64}$/i.test(tag) || !/^[a-z0-9_-]{0,48}$/i.test(point)) {
      msg.textContent = t('请检查仓库地址、项目和统计点。','Check the repository, project and point.')
      return
    }
    const host = demo ? 'https://stats.example.org' : location.origin
    const image = host + '/card/' + tag + '.svg?repo=' + repo + (point?'&point='+point:'') + (en?'':'&lang=zh-CN')
    const report = host + '/r/' + tag + (point?'?point='+point:'')
    code.value = '[![Counting · ' + repo + '](' + image + ')](' + report + ')'
    code.hidden = false
    const note = demo || location.protocol !== 'https:' ? t('请替换为自己的 HTTPS 域名。','Replace the host with your public HTTPS domain.') : ''
    if (!demo) {
      const img = new Image()
      img.alt = repo
      img.onerror = () => {
        if (!preview.contains(img)) return
        msg.textContent = t('预览失败，请确认项目公开且统计点存在。','Preview failed. Check project visibility and point.')
        img.remove()
      }
      preview.replaceChildren(img)
      img.src = image
    }
    msg.textContent = t('已生成。','Generated. ') + note
    try {
      await navigator.clipboard.writeText(code.value)
      if (msg.textContent.startsWith(t('已生成','Generated'))) msg.textContent = t('已复制。','Copied. ') + note
    } catch {
      code.focus()
      code.select()
      msg.textContent = t('请按 Ctrl+C 或 ⌘C 复制。','Press Ctrl+C or ⌘C to copy. ') + note
    }
  }
  dialog.showModal()
}
