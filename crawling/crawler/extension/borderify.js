// Extracts the page and leaves the result on the page, in the data-lighthouse-crawl attribute of <html>, where
// firefox-agent/index.py reads it (through WebDriver) and sends it to the Lighthouse server itself. The browser never
// talks to the server: an https page can't reach an http server (mixed content), and the crawl token stays out of
// the browser.

// The pages this one links to: its <a href> (and image map <area>) links, other than rel=nofollow ones, and URLs
// written out in its text. Absolute, http(s) only, without credentials, and without #fragments, which are the same
// page.
function get_page_urls() {
    const urls = new Set();
    const add = (href) => {
        try {
            const url = new URL(href, document.baseURI);
            if ((url.protocol !== "https:" && url.protocol !== "http:") || url.username || url.password) {
                return;
            }
            url.hash = "";
            urls.add(url.href);
        } catch (error) {
            // Not a URL.
        }
    };

    for (const link of document.querySelectorAll("a[href], area[href]")) {
        if (/(^|\s)nofollow(\s|$)/i.test(link.getAttribute("rel") || "")) {
            continue;
        }
        add(link.href);
    }

    const url_regex = /(?:(?:https?):\/\/)[\w/\-?=%.]+\.[\w/\-?=%.]+/g;
    for (const match of document.body.textContent.match(url_regex) || []) {
        add(match);
    }

    return [...urls];
}

// Page chrome rather than content: navigation, headers, footers, sidebars, menus, forms, and things hidden from
// readers. Matched by element and ARIA role, so it works without knowing the site.
const NOT_CONTENT = [
    "nav", "header", "footer", "aside", "form", "dialog", "menu",
    "script", "style", "noscript", "template", "iframe", "svg", "button", "select",
    "[role=navigation]", "[role=banner]", "[role=contentinfo]", "[role=complementary]",
    "[role=search]", "[role=menu]", "[role=menubar]", "[role=toolbar]", "[role=dialog]",
    "[aria-hidden=true]", "[hidden]"
].join(", ");

// The page's main content as text: its <main> (or [role=main], or <article>) if it has one, otherwise the body,
// without the page chrome above. The chrome is hidden in the live page rather than removed from a copy, because
// innerText only lays text out properly (spaces and line breaks between blocks) for rendered elements. The page is
// thrown away after the crawl, so changing it doesn't matter.
function get_main_text() {
    const root = document.querySelector("main, [role=main]") || document.querySelector("article") || document.body;
    for (const element of root.querySelectorAll(NOT_CONTENT)) {
        element.style.setProperty("display", "none", "important");
    }
    return root.innerText.replace(/[ \t]+/g, " ").replace(/\s*\n\s*/g, "\n").trim();
}

async function get_metatags() {
    try {
        // Get all meta tags
        const meta_tags = document.querySelectorAll('meta');

        // Convert meta tags to a JSON object
        const meta_json = Array.from(meta_tags).reduce((acc, meta) => {
            const name = meta.getAttribute('name') || meta.getAttribute('property');
            const content = meta.getAttribute('content');

            if (name && content) {
                acc[name] = content;
            }
            return acc;
        }, {});

        return meta_json;
    } catch (error) {
        console.log("error", error);
    }
}

async function get_linktags() {
    try {
        // Get all link tags
        const link_tags = document.querySelectorAll('link');

        // Convert link tags to a JSON object
        const link_json = Array.from(link_tags).reduce((acc, link) => {
            const rel = link.getAttribute('rel');
            const href = link.getAttribute('href');

            if (rel && href) {
                if (!acc[rel]) {
                    acc[rel] = [];
                }
                acc[rel].push(href);
            }
            return acc;
        }, {});

        return link_json;
    } catch (error) {
        console.log("error", error);
    }
}

function crawl() {
    // setTimeout(() => { console.log("HTML", document.documentElement.outerHTML); }, 5000);
    // setTimeout(() => { console.log("HTML", document.body.innerText); }, 5000);
    setTimeout(async () => {
        // console.log("test ", document.querySelectorAll('main'));

        // Links come from the whole page, before get_main_text() hides its menus and navigation.
        const urls = get_page_urls();
        const result = {
            url: window.location.href,
            content: {
                title: document.title,
                text: get_main_text(),
                // html: document.documentElement.outerHTML
                urls: urls,
                metatag: await get_metatags(),
                linktag: await get_linktags()
            }
        };
        document.documentElement.setAttribute("data-lighthouse-crawl", JSON.stringify(result));
    }, 5000);
}

// Content scripts are injected at document_idle, which can be after the page's load event has already fired (small
// pages usually are), so don't only wait for it.
if (document.readyState === "complete") {
    crawl();
} else {
    window.addEventListener("load", crawl, { once: true });
}
