// Final Forge Help: contents sidebar, search and the light/dark switch.
// Plain script, no modules: the help opens from disk (file://).
(function () {
  "use strict";
  var body = document.body;
  var root = body.getAttribute("data-root") || "";
  var here = body.getAttribute("data-page") || "";

  function store(key, value) {
    try {
      if (value === undefined) return localStorage.getItem(key);
      localStorage.setItem(key, value);
    } catch (e) { return null; }
  }
  function esc(s) {
    return String(s).replace(/[&<>"]/g, function (c) {
      return { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" }[c];
    });
  }

  // ---- theme ------------------------------------------------------------
  var themeBtn = document.getElementById("theme");
  if (themeBtn) {
    themeBtn.addEventListener("click", function () {
      var cur = document.documentElement.getAttribute("data-theme");
      if (!cur) cur = window.matchMedia && matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
      var next = cur === "dark" ? "light" : "dark";
      document.documentElement.setAttribute("data-theme", next);
      store("rs-help-theme", next);
    });
  }

  // ---- contents ---------------------------------------------------------
  var side = document.getElementById("sidebar");
  function contains(node) {
    if (node.u === here) return true;
    return (node.c || []).some(contains);
  }
  function item(node) {
    var li = document.createElement("li");
    var cls = node.u === here ? ' class="current"' : "";
    var link = node.u ? '<a href="' + root + node.u + '"' + cls + ">" + esc(node.t) + "</a>" : esc(node.t);
    if (node.c && node.c.length) {
      var open = contains(node) ? " open" : "";
      li.innerHTML = "<details" + open + "><summary>" + link + "</summary><ul></ul></details>";
      var ul = li.querySelector("ul");
      node.c.forEach(function (c) { ul.appendChild(item(c)); });
    } else {
      li.innerHTML = link;
    }
    return li;
  }
  if (side && window.RS_TOC) {
    side.innerHTML = "";
    window.RS_TOC.forEach(function (group) {
      if (group.u) {
        var ul0 = document.createElement("ul");
        ul0.appendChild(item(group));
        side.appendChild(ul0);
        return;
      }
      var h = document.createElement("div");
      h.className = "group";
      h.textContent = group.t;
      side.appendChild(h);
      var ul = document.createElement("ul");
      (group.c || []).forEach(function (c) { ul.appendChild(item(c)); });
      side.appendChild(ul);
    });
    var cur = side.querySelector("a.current");
    if (cur && cur.scrollIntoView) cur.scrollIntoView({ block: "center" });
  }
  var toggle = document.getElementById("nav-toggle");
  if (toggle) toggle.addEventListener("click", function () { body.classList.toggle("nav-open"); });

  // ---- search -----------------------------------------------------------
  // The same algorithm as SearchIndex::query in docs/gen/src/search.rs.
  var STOP = "a an and are as at be by for from has in is it its of on or that the this to was with you your can when which not but into".split(" ");
  function tokenize(text) {
    return String(text).toLowerCase().split(/[^\p{L}\p{N}_]+/u).filter(function (w) {
      return Array.from(w).length >= 2 && STOP.indexOf(w) < 0;
    });
  }
  var sortedTerms = null;
  function query(q) {
    var ix = window.RS_SEARCH;
    if (!ix) return [];
    if (!sortedTerms) sortedTerms = Object.keys(ix.terms).sort();
    var words = tokenize(q);
    if (!words.length) return [];
    var total = null;
    words.forEach(function (w) {
      var hits = {};
      // Binary search for the first term >= w, then walk the prefix.
      var lo = 0, hi = sortedTerms.length;
      while (lo < hi) { var mid = (lo + hi) >> 1; if (sortedTerms[mid] < w) lo = mid + 1; else hi = mid; }
      for (var i = lo; i < sortedTerms.length && sortedTerms[i].indexOf(w) === 0; i++) {
        var term = sortedTerms[i], list = ix.terms[term], mul = term === w ? 2 : 1;
        for (var j = 0; j < list.length; j += 2) hits[list[j]] = Math.max(hits[list[j]] || 0, list[j + 1] * mul);
      }
      if (total === null) { total = hits; return; }
      var next = {};
      Object.keys(total).forEach(function (d) { if (hits[d] !== undefined) next[d] = total[d] + hits[d]; });
      total = next;
    });
    return Object.keys(total).map(function (d) { return [+d, total[d]]; })
      .sort(function (a, b) { return b[1] - a[1] || a[0] - b[0]; })
      .map(function (x) { return x[0]; });
  }
  window.RS_QUERY = query; // for checks (docs/tools/check-search.js)
  var loading = false, onLoad = [];
  function withIndex(fn) {
    if (window.RS_SEARCH) return fn();
    onLoad.push(fn);
    if (loading) return;
    loading = true;
    var s = document.createElement("script");
    s.src = root + "assets/search-index.js";
    s.onload = function () { onLoad.splice(0).forEach(function (f) { f(); }); };
    document.head.appendChild(s);
  }

  var input = document.getElementById("q");
  var box = document.getElementById("results");
  var sel = -1;
  function render(q) {
    var hits = query(q).slice(0, 12);
    var docs = window.RS_SEARCH.docs;
    sel = -1;
    if (!q.trim()) { box.classList.remove("open"); box.innerHTML = ""; return; }
    box.innerHTML = hits.length ? hits.map(function (d) {
      var doc = docs[d];
      return '<a href="' + root + doc[1] + '"><b>' + esc(doc[0]) + "</b><small>" + esc(doc[2]) + "</small></a>";
    }).join("") + '<a href="' + root + "search.html?q=" + encodeURIComponent(q) + '"><small>All results for "' + esc(q) + '"</small></a>'
      : '<div class="empty">Nothing found for "' + esc(q) + '".</div>';
    box.classList.add("open");
  }
  if (input && box) {
    input.addEventListener("focus", function () { withIndex(function () {}); });
    input.addEventListener("input", function () { var q = input.value; withIndex(function () { render(q); }); });
    input.addEventListener("keydown", function (e) {
      var links = box.querySelectorAll("a");
      if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        e.preventDefault();
        if (!links.length) return;
        sel = (sel + (e.key === "ArrowDown" ? 1 : links.length - 1)) % links.length;
        links.forEach(function (a, i) { a.classList.toggle("sel", i === sel); });
      } else if (e.key === "Enter") {
        var target = sel >= 0 ? links[sel] : links[0];
        if (target) location.href = target.href;
        else if (input.value.trim()) location.href = root + "search.html?q=" + encodeURIComponent(input.value);
      } else if (e.key === "Escape") {
        box.classList.remove("open");
        input.blur();
      }
    });
    document.addEventListener("click", function (e) {
      if (!box.contains(e.target) && e.target !== input) box.classList.remove("open");
    });
    document.addEventListener("keydown", function (e) {
      if (e.key === "/" && document.activeElement !== input && !/INPUT|TEXTAREA/.test(document.activeElement.tagName)) {
        e.preventDefault();
        input.focus();
      }
    });
  }

  // A link to an inherited member (`Button.html#Left`) goes on to the class that describes it.
  function followInherited() {
    var h = location.hash.replace(/^#/, "");
    if (!h) return;
    var el = document.getElementById(decodeURIComponent(h));
    if (el && el.hasAttribute("data-inherited") && el.getAttribute("href")) location.replace(el.getAttribute("href"));
  }
  followInherited();
  window.addEventListener("hashchange", followInherited);

  // The search page lists every result.
  var page = document.getElementById("search-page");
  if (page) {
    var m = /[?&]q=([^&]*)/.exec(location.search);
    var q = m ? decodeURIComponent(m[1].replace(/\+/g, " ")) : "";
    if (input) input.value = q;
    var other = document.getElementById("other-search");
    if (other) other.setAttribute("href", other.getAttribute("href") + "?q=" + encodeURIComponent(q));
    withIndex(function () {
      var hits = query(q), docs = window.RS_SEARCH.docs;
      page.innerHTML = "<p>" + hits.length + ' results for "' + esc(q) + '".</p><ol class="search-page">' +
        hits.slice(0, 200).map(function (d) {
          var doc = docs[d];
          return '<li><a href="' + root + doc[1] + '"><b>' + esc(doc[0]) + "</b></a> <small>" + esc(doc[2]) + "</small><br><small>" + esc(doc[3]) + "</small></li>";
        }).join("") + "</ol>";
    });
  }
})();
