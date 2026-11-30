from selenium import webdriver
import json
import os
from urllib.parse import urlsplit

import requests

from selenium.webdriver.firefox.options import Options
from selenium.webdriver.firefox.service import Service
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

# Point the extension at this job: its content script only runs on this site
# (so a redirect elsewhere times out instead of being extracted).
manifest_path = os.path.join(extension_dir, "manifest.json")
with open(manifest_path) as f:
    manifest = json.load(f)
manifest["host_permissions"] = [f"*://{hostname}/*"]
manifest["content_scripts"][0]["matches"] = [f"*://{hostname}/*"]
with open(manifest_path, "w") as f:
    json.dump(manifest, f)

print(f"Crawling... {url}")

# Selenium 4 manages a per-session profile under TMPDIR (a tmpfs emptyDir in
# the container), so no FirefoxProfile() juggling is needed.
options = Options()
options.add_argument("-headless")
# [crawl] user_agent from the Lighthouse server's config, passed on by the agent.
options.set_preference("general.useragent.override", os.getenv("LIGHTHOUSE_USER_AGENT") or "LighthouseBot/1.0")
# Both are installed in the image (see the Dockerfile). Naming them skips
# Selenium Manager, which has no linux/aarch64 build, so it fails on arm64.
options.binary_location = os.getenv("FIREFOX_BINARY", "/usr/bin/firefox-esr")
service = Service(executable_path=os.getenv("GECKODRIVER", "/usr/local/bin/geckodriver"))

driver = webdriver.Firefox(options=options, service=service)
try:
    driver.implicitly_wait(0.5)
    driver.install_addon(extension_dir, temporary=True)
    driver.get(url)
    # The content script (borderify.js) leaves what it extracted on <html>.
    result = WebDriverWait(driver, 30).until(
        lambda d: d.execute_script("return document.documentElement.getAttribute('data-lighthouse-crawl')")
    )
finally:
    driver.quit()

# Sent from here rather than from the page: the token never enters the browser,
# and an https page couldn't reach an http server anyway (mixed content).
resp = requests.post(
    host + "/api/native-v1/crawler/index",
    json={"actions": [json.loads(result)]},
    headers={"Authorization": "Crawler " + token},
    timeout=30,
)
if not resp.ok:
    raise SystemExit(f"Lighthouse rejected the page ({resp.status_code}): {resp.text[:500]}")
print(f"Indexed {url}")
