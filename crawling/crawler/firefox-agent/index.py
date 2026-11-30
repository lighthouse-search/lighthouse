from selenium import webdriver
import json
import os
from urllib.parse import urlsplit

from selenium.webdriver.firefox.options import Options
from selenium.webdriver.support.ui import WebDriverWait

# One container crawls one URL. The crawler agent on the VPS (`lighthouse
# crawler run`) claims the job from the queue and starts this container with
# the URL and a crawl token signed by the VPS's key. The token only lets us
# index pages on this URL's site, so if a page compromises the container it can
# only affect its own site's results, and the container is thrown away after.
host = os.environ["lighthouse_host"].rstrip("/")
url = os.environ["LIGHTHOUSE_CRAWL_URL"]
token = os.environ["LIGHTHOUSE_CRAWL_TOKEN"]
extension_dir = os.getenv(
    "EXTENSION_DIR",
    os.path.join(os.path.dirname(__file__), "..", "extension"),
)

# Match patterns can't hold a port, so this is just the hostname.
hostname = urlsplit(url).hostname
if not hostname:
    raise SystemExit(f"Not a crawlable URL: {url}")

# Point the extension at this job: its content script only runs on this site,
# and posts back to the Lighthouse server with the token.
manifest_path = os.path.join(extension_dir, "manifest.json")
with open(manifest_path) as f:
    manifest = json.load(f)
manifest["host_permissions"] = [f"*://{hostname}/*", host + "/*"]
manifest["content_scripts"][0]["matches"] = [f"*://{hostname}/*"]
with open(manifest_path, "w") as f:
    json.dump(manifest, f)

script_path = os.path.join(extension_dir, "borderify.js")
with open(script_path) as f:
    script = f.read()
script = script.replace('"__LIGHTHOUSE_HOST__"', json.dumps(host))
script = script.replace('"__LIGHTHOUSE_CRAWL_TOKEN__"', json.dumps(token))
with open(script_path, "w") as f:
    f.write(script)

print(f"Crawling... {url}")

# Selenium 4 manages a per-session profile under TMPDIR (a tmpfs emptyDir in
# the container), so no FirefoxProfile() juggling is needed.
options = Options()
options.add_argument("-headless")
options.set_preference("general.useragent.override", "LighthouseBot/1.0")

driver = webdriver.Firefox(options=options)
try:
    driver.implicitly_wait(0.5)
    driver.install_addon(extension_dir, temporary=True)
    driver.get(url)
    # The content script (borderify.js) navigates to about:blank after POSTing
    # the page back — that's our signal that the page is done.
    WebDriverWait(driver, 30).until(lambda d: d.current_url == "about:blank")
finally:
    driver.quit()
