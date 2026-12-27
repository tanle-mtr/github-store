(() => {
  const root = document.documentElement;
  const $ = (s) => document.querySelector(s);
  const $$ = (s) => Array.from(document.querySelectorAll(s));

  // ---------------- Theme ----------------
  const THEME_KEY = 'gs-docs-theme';
  const saved = localStorage.getItem(THEME_KEY);
  if (saved === 'light' || saved === 'dark') {
    root.setAttribute('data-theme', saved);
  } else if (window.matchMedia && window.matchMedia('(prefers-color-scheme: light)').matches) {
    root.setAttribute('data-theme', 'light');
  }
  function toggleTheme() {
    const next = root.getAttribute('data-theme') === 'dark' ? 'light' : 'dark';
    root.setAttribute('data-theme', next);
    localStorage.setItem(THEME_KEY, next);
  }
  $('#themeBtn').addEventListener('click', toggleTheme);
  $('#themeBtnSide').addEventListener('click', toggleTheme);

  // ---------------- Mobile drawer ----------------
  const sidebar = $('#sidebar');
  const overlay = $('#drawerOverlay');
  function closeDrawer() {
    sidebar.classList.remove('open');
    overlay.classList.remove('open');
  }
  $('#menuBtn').addEventListener('click', () => {
    sidebar.classList.toggle('open');
    overlay.classList.toggle('open');
  });
  overlay.addEventListener('click', closeDrawer);

  // ---------------- Navigation / Scroll spy ----------------
  const navLinks = $$('.nav-link');
  const sections = navLinks.map((a) => $(a.getAttribute('href'))).filter(Boolean);
  const crumb = $('#crumb');
  function setActive(id) {
    navLinks.forEach((a) => a.classList.toggle('active', a.dataset.nav === id));
    const cur = navLinks.find((a) => a.dataset.nav === id);
    if (cur) {
      crumb.innerHTML = `${cur.textContent.trim()} <span>GitHub Store Rust Docs</span>`;
    }
  }
  function onScroll() {
    const y = window.scrollY + 120;
    let activeId = sections[0] ? sections[0].id : 'overview';
    for (const sec of sections) {
      if (sec.offsetTop <= y) activeId = sec.id;
    }
    setActive(activeId);
  }
  window.addEventListener('scroll', onScroll, { passive: true });
  navLinks.forEach((a) => a.addEventListener('click', () => {
    closeDrawer();
    setActive(a.dataset.nav);
  }));
  if (location.hash) {
    const el = $(location.hash);
    if (el) setTimeout(() => el.scrollIntoView(), 60);
  }
  onScroll();

  // ---------------- Copy code ----------------
  const toast = $('#toast');
  let toastTimer = null;
  function showToast(msg) {
    toast.textContent = msg;
    toast.classList.add('show');
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => toast.classList.remove('show'), 1600);
  }
  $$('.copy-btn').forEach((btn) => {
    btn.addEventListener('click', async () => {
      const code = btn.parentElement.querySelector('pre')?.innerText || '';
      try {
        await navigator.clipboard.writeText(code);
        showToast('已复制到剪贴板');
      } catch {
        const ta = document.createElement('textarea');
        ta.value = code;
        document.body.appendChild(ta);
        ta.select();
        document.execCommand('copy');
        ta.remove();
        showToast('已复制到剪贴板');
      }
    });
  });

  // ---------------- Search ----------------
  const modal = $('#searchModal');
  const input = $('#searchInput');
  const results = $('#searchResults');
  let selected = 0;
  let matches = [];

  const index = sections.map((sec) => {
    const title = (sec.querySelector('h1')?.textContent || sec.id).trim();
    const text = sec.innerText.replace(/\s+/g, ' ').trim();
    return { id: sec.id, title, text };
  });

  function renderSearch(q) {
    const needle = q.trim().toLowerCase();
    if (!needle) {
      matches = index.slice(0, 8);
    } else {
      const scored = index.map((item) => {
        const t = item.title.toLowerCase();
        const body = item.text.toLowerCase();
        let score = 0;
        if (t.includes(needle)) score += 20;
        if (body.includes(needle)) {
          score += 5;
          const pos = body.indexOf(needle);
          return { item, score, snippet: body.slice(Math.max(0, pos - 40), pos + 90) };
        }
        // Per-character fuzzy fallback for CJK queries
        let ok = true;
        for (const ch of needle) {
          if (!body.includes(ch)) { ok = false; break; }
        }
        if (ok) return { item, score: 1, snippet: body.slice(0, 110) };
        return null;
      }).filter(Boolean).sort((a, b) => b.score - a.score);
      matches = scored.map((x) => ({ ...x.item, snippet: x.snippet }));
    }
    selected = 0;
    results.innerHTML = matches.length
      ? matches.map((m, i) => `<div class="search-item ${i === 0 ? 'sel' : ''}" data-id="${m.id}"><b>${m.title}</b><small>${(m.snippet || m.text).replace(/</g, '&lt;')}</small></div>`).join('')
      : '<div class="search-empty">没有找到匹配内容，试试「翻译」「下载」「自动更新」等关键词</div>';
    $$('.search-item').forEach((el) => el.addEventListener('click', () => goTo(el.dataset.id)));
  }
  function goTo(id) {
    modal.classList.remove('open');
    closeDrawer();
    const el = document.getElementById(id);
    if (el) {
      el.scrollIntoView({ behavior: 'smooth' });
      history.replaceState(null, '', '#' + id);
      setActive(id);
    }
  }
  function openSearch() {
    modal.classList.add('open');
    input.value = '';
    renderSearch('');
    setTimeout(() => input.focus(), 20);
  }
  function closeSearch() { modal.classList.remove('open'); }
  $('#searchBtn').addEventListener('click', openSearch);
  modal.addEventListener('click', (e) => { if (e.target === modal) closeSearch(); });
  input.addEventListener('input', () => renderSearch(input.value));
  input.addEventListener('keydown', (e) => {
    const items = $$('.search-item');
    if (e.key === 'ArrowDown') { selected = Math.min(selected + 1, items.length - 1); }
    else if (e.key === 'ArrowUp') { selected = Math.max(selected - 1, 0); }
    else if (e.key === 'Enter' && matches[selected]) { goTo(matches[selected].id); return; }
    else return;
    e.preventDefault();
    items.forEach((el, i) => el.classList.toggle('sel', i === selected));
  });
  document.addEventListener('keydown', (e) => {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') { e.preventDefault(); openSearch(); }
    else if (e.key === 'Escape') { closeSearch(); closeDrawer(); }
  });
})();
