// Extracts the page and leaves the result on the page, in the data-lighthouse-crawl attribute of <html>, where
// firefox-agent/index.py reads it (through WebDriver) and sends it to the Lighthouse server itself. The browser never
// talks to the server: an https page can't reach an http server (mixed content), and the crawl token stays out of
// the browser.

async function get_page_urls(text) {
    const url_regex = /(?:(?:https?):\/\/)[\w/\-?=%.]+\.[\w/\-?=%.]+/g;
    const text_array = text.match(url_regex);
    console.log("URL SPLIT", text_array);
    if (text_array == null) {
        return [];
    }

    let urls = [];
    for (const element of text_array) {
        if (element.startsWith("https://") == false && element.startsWith("http://") == false) {
            continue;
        }
        
        try {
            const url = new URL(element);

            if (url.username || url.password) {
                // Skip URLs with authentication info
                continue;
            }

            // Didn't error - we found a url!
            urls.push(url.href);
        } catch (error) {
            // Error'd - most likely not a URL.
        }
    }

    return urls;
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

        const urls = await get_page_urls(document.body.textContent);
        const result = {
            url: window.location.href,
            content: {
                title: document.title,
                text: document.body.outerText,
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
