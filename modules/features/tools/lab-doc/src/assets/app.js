/* lab-doc — interactions client (vanilla, zéro dépendance).
 *
 * Le site fonctionne sans JS : ce fichier n'ajoute que du confort (palette,
 * thème clair, copie de code, sommaire actif, horodatage relatif, re-rendu
 * Mermaid au changement de thème). Aucun appel réseau : la palette est
 * construite depuis le DOM (les href déjà réécrits par le bundle hors ligne).
 */
(() => {
  "use strict";

  const root = document.documentElement;
  const $ = (selector, scope = document) => scope.querySelector(selector);
  const $$ = (selector, scope = document) =>
    Array.from(scope.querySelectorAll(selector));

  /* ---------- Thème ---------- */
  const themeButton = $("#theme-toggle");

  const applyTheme = (theme) => {
    root.dataset.theme = theme;
    const meta = $('meta[name="theme-color"]');
    if (meta) {
      meta.setAttribute("content", theme === "light" ? "#fafbfc" : "#0b0e14");
    }
    if (themeButton) {
      themeButton.setAttribute(
        "aria-pressed",
        theme === "light" ? "true" : "false",
      );
      themeButton.setAttribute(
        "aria-label",
        theme === "light" ? "Passer en thème sombre" : "Passer en thème clair",
      );
      themeButton.title =
        theme === "light" ? "Passer en thème sombre" : "Passer en thème clair";
    }
    document.dispatchEvent(new CustomEvent("labdoc:theme", { detail: theme }));
  };

  if (themeButton) {
    themeButton.addEventListener("click", () => {
      const next = root.dataset.theme === "light" ? "dark" : "light";
      try {
        localStorage.setItem("lab-doc-theme", next);
      } catch {
        /* stockage indisponible : le thème reste valable pour la page */
      }
      applyTheme(next);
    });
    applyTheme(root.dataset.theme === "light" ? "light" : "dark");
  }

  /* ---------- Palette de commandes ---------- */
  const palette = $("#palette");
  const paletteInput = $("#palette-input");
  const paletteList = $("#palette-list");
  let paletteItems = [];
  let paletteResults = [];
  let paletteCursor = 0;

  const readRecents = () => {
    try {
      const raw = JSON.parse(localStorage.getItem("lab-doc-recent") || "[]");
      return Array.isArray(raw) ? raw : [];
    } catch {
      return [];
    }
  };

  const pushRecent = (item) => {
    const recents = readRecents().filter((entry) => entry.href !== item.href);
    recents.unshift({ title: item.title, href: item.href });
    try {
      localStorage.setItem(
        "lab-doc-recent",
        JSON.stringify(recents.slice(0, 5)),
      );
    } catch {
      /* sans stockage, pas de récents */
    }
  };

  const buildPaletteIndex = () => {
    const index = [];
    const seen = new Set();
    $$(".sidebar a[href]").forEach((link) => {
      const href = link.getAttribute("href");
      if (!href || seen.has(href)) {
        return;
      }
      seen.add(href);
      const section =
        link
          .closest(".side-section")
          ?.querySelector(".side-section-title")
          ?.textContent?.trim() ||
        link
          .closest(".side-group")
          ?.querySelector(".side-heading")
          ?.textContent?.trim() ||
        "";
      const icon = link.querySelector(".side-icon svg");
      index.push({
        title: link.textContent.trim(),
        href,
        section,
        icon: icon ? icon.cloneNode(true) : null,
      });
    });
    index.push({
      title: "Basculer le thème clair / sombre",
      href: "#theme",
      section: "Actions",
      icon: null,
    });
    readRecents().forEach((recent) => {
      if (!seen.has(recent.href)) {
        seen.add(recent.href);
        index.push({ ...recent, section: "Récents", icon: null });
      }
    });
    return index;
  };

  const matchScore = (query, text) => {
    const q = query.toLowerCase();
    const t = text.toLowerCase();
    if (!q) {
      return 1;
    }
    const position = t.indexOf(q);
    if (position >= 0) {
      return 100 - Math.min(position, 60) + (t.startsWith(q) ? 40 : 0);
    }
    let cursor = 0;
    for (const char of t) {
      if (char === q[cursor]) {
        cursor += 1;
        if (cursor === q.length) {
          return 5;
        }
      }
    }
    return -1;
  };

  const sectionRank = (section) => {
    if (section === "Récents") {
      return 0;
    }
    if (section === "Actions") {
      return 1;
    }
    if (section === "Le lab") {
      return 2;
    }
    return 3;
  };

  const renderPalette = () => {
    if (!paletteList) {
      return;
    }
    const query = paletteInput ? paletteInput.value.trim() : "";
    paletteResults = paletteItems
      .map((item) => ({
        item,
        score: Math.max(
          matchScore(query, item.title),
          matchScore(query, item.section || ""),
        ),
      }))
      .filter((entry) => entry.score > 0)
      .sort((a, b) => {
        const rank = sectionRank(a.item.section) - sectionRank(b.item.section);
        if (rank !== 0) {
          return rank;
        }
        const section = (a.item.section || "").localeCompare(
          b.item.section || "",
        );
        if (section !== 0) {
          return section;
        }
        return b.score - a.score || a.item.title.localeCompare(b.item.title);
      })
      .slice(0, 40)
      .map((entry) => entry.item);
    paletteList.textContent = "";
    if (paletteResults.length === 0) {
      const empty = document.createElement("li");
      empty.className = "palette-empty";
      empty.textContent = "Aucun résultat";
      paletteCursor = 0;
      return;
    }
    paletteCursor = Math.min(paletteCursor, paletteResults.length - 1);
    let currentSection = null;
    paletteResults.forEach((item, index) => {
      if (item.section && item.section !== currentSection) {
        currentSection = item.section;
        const header = document.createElement("li");
        header.className = "palette-group";
        header.setAttribute("role", "presentation");
        header.textContent = item.section;
        paletteList.appendChild(header);
      }
      const entry = document.createElement("li");
      const button = document.createElement("button");
      button.type = "button";
      button.className = "palette-item";
      button.setAttribute("role", "option");
      button.setAttribute(
        "aria-selected",
        index === paletteCursor ? "true" : "false",
      );
      if (item.icon) {
        const wrap = document.createElement("span");
        wrap.className = "side-icon";
        wrap.appendChild(item.icon);
        button.appendChild(wrap);
      }
      const title = document.createElement("span");
      title.textContent = item.title;
      button.appendChild(title);
      button.addEventListener("click", () => selectPaletteItem(item));
      button.addEventListener("mousemove", () => {
        paletteCursor = index;
        $$(".palette-item", paletteList).forEach((node, nodeIndex) =>
          node.setAttribute(
            "aria-selected",
            nodeIndex === paletteCursor ? "true" : "false",
          ),
        );
      });
      entry.appendChild(button);
      paletteList.appendChild(entry);
    });
    const selected = paletteList.querySelector('[aria-selected="true"]');
    if (selected && selected.scrollIntoView) {
      selected.scrollIntoView({ block: "nearest" });
    }
  };

  const selectPaletteItem = (item) => {
    closePalette();
    if (item.href === "#theme") {
      themeButton?.click();
      return;
    }
    pushRecent(item);
    window.location.href = item.href;
  };

  const openPalette = () => {
    if (!palette || !paletteInput) {
      return;
    }
    paletteItems = buildPaletteIndex();
    paletteInput.value = "";
    paletteCursor = 0;
    renderPalette();
    if (typeof palette.showModal === "function") {
      palette.showModal();
    } else {
      palette.setAttribute("open", "");
    }
    paletteInput.focus();
  };

  const closePalette = () => {
    if (!palette) {
      return;
    }
    if (typeof palette.close === "function" && palette.open) {
      palette.close();
    } else {
      palette.removeAttribute("open");
    }
  };

  $(".palette-open")?.addEventListener("click", openPalette);
  paletteInput?.addEventListener("input", () => {
    paletteCursor = 0;
    renderPalette();
  });
  paletteInput?.addEventListener("keydown", (event) => {
    const options = $$(".palette-item", paletteList);
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      if (options.length === 0) {
        return;
      }
      paletteCursor =
        (paletteCursor +
          (event.key === "ArrowDown" ? 1 : -1) +
          options.length) %
        options.length;
      options.forEach((node, index) =>
        node.setAttribute(
          "aria-selected",
          index === paletteCursor ? "true" : "false",
        ),
      );
      options[paletteCursor].scrollIntoView({ block: "nearest" });
    }
    if (event.key === "Enter") {
      event.preventDefault();
      const selected = paletteResults[paletteCursor];
      if (selected) {
        selectPaletteItem(selected);
      }
    }
    if (event.key === "Escape") {
      closePalette();
    }
  });
  palette?.addEventListener("click", (event) => {
    if (event.target === palette) {
      closePalette();
    }
  });

  /* ---------- Navigation clavier des résultats de recherche ---------- */
  const resultsBox = $("#results");
  const searchPageInput = $(".search-page-input");
  if (resultsBox && searchPageInput) {
    const resultLinks = () => $$(".search-hit a.hit-title", resultsBox);
    const focusResult = (index) => {
      const links = resultLinks();
      if (links.length === 0) {
        return;
      }
      const bounded = Math.max(0, Math.min(index, links.length - 1));
      links[bounded].focus();
    };
    searchPageInput.addEventListener("keydown", (event) => {
      if (event.key === "ArrowDown") {
        event.preventDefault();
        focusResult(0);
      }
    });
    resultsBox.addEventListener("keydown", (event) => {
      const current = resultLinks().indexOf(document.activeElement);
      if (event.key === "ArrowDown") {
        event.preventDefault();
        focusResult(current + 1);
      } else if (event.key === "ArrowUp") {
        event.preventDefault();
        if (current <= 0) {
          searchPageInput.focus();
        } else {
          focusResult(current - 1);
        }
      } else if (event.key === "Escape") {
        searchPageInput.focus();
      }
    });
  }

  document.addEventListener("keydown", (event) => {
    const typing = ["INPUT", "TEXTAREA", "SELECT"].includes(
      document.activeElement?.tagName || "",
    );
    if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "k") {
      event.preventDefault();
      palette?.open ? closePalette() : openPalette();
      return;
    }
    if (event.key === "/" && !typing && !palette?.open) {
      const search = $(".search-input");
      if (search) {
        event.preventDefault();
        search.focus();
      }
    }
  });

  /* ---------- Sidebar : filtre + repli persisté ---------- */
  const sidebar = $(".sidebar");
  const sideFilter = $("#side-filter");
  const sideEmpty = $(".side-empty");

  const applySideFilter = () => {
    if (!sidebar || !sideFilter) {
      return;
    }
    const query = sideFilter.value.trim().toLowerCase();
    sidebar.classList.toggle("is-filtering", query.length > 0);
    $$(".side-section", sidebar).forEach((section) => {
      let visible = 0;
      $$("li", section).forEach((item) => {
        const match = item.textContent.toLowerCase().includes(query);
        item.classList.toggle("is-hidden", !match);
        visible += match ? 1 : 0;
      });
      section.classList.toggle("is-hidden", visible === 0);
      if (query && visible > 0) {
        section.open = true;
      } else if (!query) {
        const key = section.dataset.key;
        let stored = null;
        try {
          stored = localStorage.getItem(`lab-doc-nav-${key}`);
        } catch {
          /* pas de stockage */
        }
        section.open = stored === null ? section.open : stored === "open";
      }
    });
    $$(".side-group", sidebar).forEach((group) => {
      if (group.querySelector(".side-section")) {
        const anyVisible = $$(".side-section", group).some(
          (section) => !section.classList.contains("is-hidden"),
        );
        group.classList.toggle("is-hidden", !anyVisible);
      } else {
        let visible = 0;
        $$("li", group).forEach((item) => {
          const match = item.textContent.toLowerCase().includes(query);
          item.classList.toggle("is-hidden", !match);
          visible += match ? 1 : 0;
        });
        group.classList.toggle("is-hidden", visible === 0);
      }
    });
    if (sideEmpty) {
      const anyVisible = $$("li", sidebar).some(
        (item) => !item.classList.contains("is-hidden"),
      );
      sideEmpty.classList.toggle("is-visible", !anyVisible);
    }
  };

  sideFilter?.addEventListener("input", applySideFilter);
  $$(".side-section", sidebar || document).forEach((section) => {
    const key = section.dataset.key;
    try {
      const stored = localStorage.getItem(`lab-doc-nav-${key}`);
      if (stored !== null) {
        section.open = stored === "open";
      }
    } catch {
      /* pas de stockage */
    }
    section.addEventListener("toggle", () => {
      try {
        localStorage.setItem(
          `lab-doc-nav-${key}`,
          section.open ? "open" : "closed",
        );
      } catch {
        /* pas de stockage */
      }
    });
  });

  /* ---------- Drawer mobile ---------- */
  const navToggle = $("#nav-toggle");
  $$(".sidebar a").forEach((link) =>
    link.addEventListener("click", () => {
      if (navToggle) {
        navToggle.checked = false;
      }
    }),
  );
  document.addEventListener("keydown", (event) => {
    if (event.key === "Escape" && navToggle?.checked) {
      navToggle.checked = false;
    }
  });

  /* ---------- Sommaire « Sur cette page » ---------- */
  const tocLinks = $$(".toc a[href^='#']");
  if (tocLinks.length > 0 && "IntersectionObserver" in window) {
    const byId = new Map(
      tocLinks.map((link) => [link.getAttribute("href").slice(1), link]),
    );
    const headings = $$(".content h2[id], .content h3[id]");
    const observer = new IntersectionObserver(
      (entries) => {
        entries.forEach((entry) => {
          if (!entry.isIntersecting) {
            return;
          }
          tocLinks.forEach((link) => link.classList.remove("active"));
          byId.get(entry.target.id)?.classList.add("active");
        });
      },
      { rootMargin: "-15% 0px -70% 0px", threshold: 0 },
    );
    headings.forEach((heading) => observer.observe(heading));
  }

  /* ---------- Ancres de titres ---------- */
  $$(".content h2[id], .content h3[id], .content h4[id]").forEach((heading) => {
    if (heading.querySelector(".heading-anchor")) {
      return;
    }
    const anchor = document.createElement("a");
    anchor.className = "heading-anchor";
    anchor.href = `#${heading.id}`;
    anchor.textContent = "#";
    anchor.setAttribute("aria-label", "Lien vers cette section");
    heading.appendChild(anchor);
  });

  /* ---------- Blocs de code : badge de langage + copie ---------- */
  $$(".content pre > code").forEach((code) => {
    const pre = code.parentElement;
    if (!pre || pre.closest(".code-wrap")) {
      return;
    }
    const wrap = document.createElement("div");
    wrap.className = "code-wrap";
    const head = document.createElement("div");
    head.className = "code-head";
    const language = document.createElement("span");
    language.className = "code-lang";
    const match = /language-([\w+-]+)/.exec(code.className);
    language.textContent = match ? match[1] : "texte";
    const copy = document.createElement("button");
    copy.type = "button";
    copy.className = "copy-btn";
    copy.textContent = "Copier";
    copy.addEventListener("click", () => {
      const text = code.textContent;
      const done = () => {
        copy.textContent = "Copié";
        copy.classList.add("copied");
        window.setTimeout(() => {
          copy.textContent = "Copier";
          copy.classList.remove("copied");
        }, 1600);
      };
      if (navigator.clipboard?.writeText) {
        navigator.clipboard
          .writeText(text)
          .then(done, () => fallbackCopy(text, done));
      } else {
        fallbackCopy(text, done);
      }
    });
    head.appendChild(language);
    head.appendChild(copy);
    pre.parentNode.insertBefore(wrap, pre);
    wrap.appendChild(head);
    wrap.appendChild(pre);
  });

  const fallbackCopy = (text, done) => {
    const area = document.createElement("textarea");
    area.value = text;
    area.setAttribute("readonly", "");
    area.style.position = "fixed";
    area.style.opacity = "0";
    document.body.appendChild(area);
    area.select();
    try {
      document.execCommand("copy");
      done();
    } catch {
      /* copie manuelle */
    }
    document.body.removeChild(area);
  };

  /* ---------- Horodatage relatif des fragments live ---------- */
  const updateTimes = () => {
    $$("time[data-ts]").forEach((time) => {
      const seconds = Math.max(
        0,
        Math.round(Date.now() / 1000 - Number(time.dataset.ts)),
      );
      time.textContent =
        seconds < 5
          ? "à l'instant"
          : seconds < 60
            ? `il y a ${seconds} s`
            : seconds < 3600
              ? `il y a ${Math.round(seconds / 60)} min`
              : `il y a ${Math.round(seconds / 3600)} h`;
    });
  };
  updateTimes();
  window.setInterval(updateTimes, 1000);

  /* ---------- Confirmation stylée des actions (htmx:confirm) ---------- */
  const confirmDialog = $("#confirm-dialog");
  let confirmResolve = null;

  const settleConfirm = (accepted) => {
    if (confirmDialog?.open) {
      confirmDialog.close();
    }
    const resolve = confirmResolve;
    confirmResolve = null;
    if (resolve) {
      resolve(accepted);
    }
  };

  const askConfirm = (message) =>
    new Promise((resolve) => {
      if (!confirmDialog || typeof confirmDialog.showModal !== "function") {
        resolve(window.confirm(message));
        return;
      }
      confirmResolve = resolve;
      const messageNode = $("#confirm-message");
      if (messageNode) {
        messageNode.textContent = message;
      }
      const okButton = $("#confirm-ok");
      if (okButton) {
        okButton.textContent = /^Démarrer/.test(message)
          ? "Démarrer"
          : "Confirmer";
      }
      confirmDialog.showModal();
      okButton?.focus();
    });

  $("#confirm-ok")?.addEventListener("click", () => settleConfirm(true));
  $("#confirm-cancel")?.addEventListener("click", () => settleConfirm(false));
  confirmDialog?.addEventListener("cancel", (event) => {
    event.preventDefault();
    settleConfirm(false);
  });
  confirmDialog?.addEventListener("click", (event) => {
    if (event.target === confirmDialog) {
      settleConfirm(false);
    }
  });

  document.body.addEventListener("htmx:confirm", (event) => {
    const question = event.detail?.question;
    if (!question) {
      return;
    }
    event.preventDefault();
    askConfirm(question).then((accepted) => {
      if (accepted) {
        event.detail.issueRequest(true);
      }
    });
  });

  /* ---------- htmx ---------- */
  document.body.addEventListener("htmx:afterSwap", updateTimes);
  document.body.addEventListener("htmx:responseError", (event) => {
    const target = event.detail?.target;
    if (!target || !target.id || !target.id.startsWith("result-")) {
      return;
    }
    target.textContent = "";
    const span = document.createElement("span");
    span.className = "dot ko";
    span.textContent = `${event.detail.xhr.status} — ${event.detail.xhr.responseText}`;
    target.appendChild(span);
  });

  /* ---------- Mermaid : re-rendu au changement de thème ---------- */
  const mermaidNodes = $$(".mermaid");
  if (mermaidNodes.length > 0 && window.mermaid) {
    mermaidNodes.forEach((node) => {
      node.dataset.src = node.textContent;
    });
    const runMermaid = () => {
      window.mermaid.initialize({
        startOnLoad: false,
        theme: root.dataset.theme === "light" ? "neutral" : "dark",
        themeVariables: { fontSize: "16px" },
        flowchart: { useMaxWidth: false },
      });
      mermaidNodes.forEach((node) => {
        node.removeAttribute("data-processed");
        node.textContent = node.dataset.src;
      });
      window.mermaid.run({ nodes: mermaidNodes }).catch(() => {});
    };
    if (root.dataset.theme === "light") {
      runMermaid();
    }
    document.addEventListener("labdoc:theme", runMermaid);
  }

  /* ---------- Retour en haut ---------- */
  const toTop = $("#to-top");
  if (toTop) {
    const onScroll = () =>
      toTop.classList.toggle("visible", window.scrollY > 480);
    window.addEventListener("scroll", onScroll, { passive: true });
    onScroll();
    toTop.addEventListener("click", () =>
      window.scrollTo({ top: 0, behavior: "smooth" }),
    );
  }
})();
