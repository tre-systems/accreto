# /// script
# requires-python = ">=3.11"
# dependencies = ["selenium>=4.40,<5"]
# ///
"""Run against a local build or deployed site in a fresh, WebGPU-capable Firefox."""

import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from urllib.parse import parse_qs, urlsplit

from selenium import webdriver
from selenium.webdriver.common.action_chains import ActionChains
from selenium.webdriver.common.by import By
from selenium.webdriver.common.keys import Keys
from selenium.webdriver.support import expected_conditions as expected
from selenium.webdriver.support.ui import Select, WebDriverWait


def check_install(browser):
    WebDriverWait(browser, 45).until(
        lambda b: b.execute_script("return !!navigator.serviceWorker.controller")
    )
    result = browser.execute_async_script("""
        const done = arguments[0];
        (async () => {
            const manifest = await (await fetch(document.querySelector('link[rel="manifest"]').href)).json();
            const touches = [...document.querySelectorAll('link[rel="apple-touch-icon"]')];
            for (const {src, sizes} of [...manifest.icons, ...manifest.screenshots,
                ...touches.map(link => ({src: link.href, sizes: link.sizes.value}))]) {
                const img = new Image();
                img.src = src;
                await img.decode();
                if (img.naturalWidth + 'x' + img.naturalHeight !== sizes) throw Error(src);
            }
            const name = (await caches.keys()).find(key => key.startsWith('accreto-'));
            const cache = await caches.open(name);
            const paths = (await cache.keys()).map(req => req.url.slice(location.origin.length));
            return { paths, apple: touches.map(link => link.sizes.value), display: manifest.display };
        })().then(done, err => done(String(err)));
    """)
    assert isinstance(result, dict), result
    assert result["display"] == "standalone"
    assert {"152x152", "167x167", "180x180"}.issubset(result["apple"])
    paths = result["paths"]
    assert {"/", "/physics", "/data/solar-reference.csv"}.issubset(paths)
    assert any(p.endswith(".wasm") for p in paths)
    assert any(p.startswith("/orbit-worker.") for p in paths)
    assert all("?" not in p and not p.startswith("/api/") for p in paths)
    print("Install icons, previews and offline cache passed")


def check(browser, base, downloads):
    wait = WebDriverWait(browser, 45, poll_frequency=0.12)
    js = browser.execute_script

    def element(name):
        return browser.find_element(By.ID, name)

    def open_controls(tab=None):
        toggle = element("controls-toggle")
        if toggle.get_attribute("aria-expanded") != "true":
            wait.until(expected.element_to_be_clickable((By.ID, "controls-toggle"))).click()
            wait.until(lambda _: element("controls-body").is_displayed())
        if tab:
            wait.until(expected.element_to_be_clickable((By.ID, tab))).click()

    def click(name):
        wait.until(expected.element_to_be_clickable((By.ID, name))).click()

    def key(value):
        browser.switch_to.active_element.send_keys(value)

    def viewport(width, height):
        browser.browsing_context.set_viewport(
            browser.current_window_handle, {"width": width, "height": height}
        )
        wait.until(lambda _: js("return window.innerWidth") == width)

    viewport(1200, 810)
    browser.get(base + "?scenario=trappist-resonant&seed=20260708")
    wait.until(
        lambda _: (
            element("error-banner").is_displayed()
            or element("stamp-age").text not in ("", "0.00 Myr")
        )
    )
    assert not element("error-banner").is_displayed(), element("error-banner").text
    check_install(browser)

    def check_speed():
        clock = element("clock-speed-slider")
        label = clock.get_attribute("aria-valuetext")
        assert label == element("clock-speed-readout").text
        return float(label.removesuffix("×"))

    assert check_speed() == 0.3
    clock = element("clock-speed-slider")
    clock.send_keys(Keys.HOME)
    assert check_speed() == 0.00001
    clock.send_keys(Keys.ARROW_RIGHT)
    assert check_speed() > 0.00001
    clock.send_keys(Keys.END)
    assert check_speed() == 100
    wait.until(lambda _: element("stage-rate").get_property("textContent").endswith("×"))
    wait.until(lambda _: float(element("stamp-age").text.split()[0]) >= 1.0)
    click("clock-play-btn")
    click("chart-analysis")
    wait.until(lambda _: "orbital yr" in element("analysis-time").text)
    assert "20260708" in element("analysis-system").text
    disk_meta = element("analysis-disk").text
    assert "Initial disk" in disk_meta and "MMSN" in disk_meta and "Z☉" in disk_meta
    assert element("analysis-play").get_attribute("aria-label") == "Resume simulation"
    assert element("analysis-rate").text == "100×"
    plot = element("analysis-canvas")
    assert js(
        """
        const c = arguments[0];
        return c.width >= c.clientWidth && c.height >= c.clientHeight &&
          c.getContext('2d').getImageData(0,0,c.width,c.height).data.some(v => v > 100);
    """,
        plot,
    )
    first = element("analysis-time").text
    for width, height in [(320, 568), (390, 844), (844, 390), (1200, 810)]:
        viewport(width, height)
        assert js("return arguments[0].scrollWidth <= innerWidth", element("analysis"))
        assert "NaN" not in element("analysis").text
    click("analysis-ranges")
    assert element("analysis-ranges").is_selected()
    click("analysis-pebbles")
    assert "small bodies in HZ" in element("analysis-stock").text
    click("analysis-small")
    assert "pebbles in HZ" in element("analysis-stock").text
    click("analysis-small")
    assert "small solids in HZ" in element("analysis-stock").text
    element("analysis-speed").send_keys(Keys.HOME)
    assert element("analysis-rate").text == "0.00001×"
    assert first == element("analysis-time").text
    element("analysis-speed").send_keys(Keys.END)
    key(Keys.ESCAPE)
    wait.until(lambda _: not element("analysis").is_displayed())
    open_controls("tab-run")
    click("open-compare")
    assert browser.switch_to.active_element.id == element("lab-compare").id
    click("pin-system")
    wait.until(lambda _: element("trial-z").is_displayed())
    Select(element("trial-z")).select_by_value("same")
    click("run-trial")
    wait.until(lambda _: "Reached" in element("compare-status").text)
    rows = element("compare-rows").find_elements(By.TAG_NAME, "tr")
    values = {}
    for row in rows:
        pinned, current = [cell.text for cell in row.find_elements(By.TAG_NAME, "td")]
        assert pinned and pinned == current, row.text
        values[row.find_element(By.TAG_NAME, "th").text] = pinned
    assert values["Physics"] == "V1"
    assert values["Seed"] == "20260708" and int(values["Planets"]) > 0
    print("Age-matched replay", values)

    for width, height in [(320, 568), (844, 390), (390, 812)]:
        viewport(width, height)
        assert js("""
            const lab = document.getElementById('system-lab');
            const box = lab.getBoundingClientRect();
            return lab.scrollWidth <= lab.clientWidth && box.left >= 0 &&
                box.right <= innerWidth && box.top >= 0 && box.bottom <= innerHeight;
        """), (width, height)
    key(Keys.ESCAPE)
    wait.until(
        lambda _: browser.switch_to.active_element.id == element("controls-toggle").id
    )
    strip = element("lineup-canvas")
    strip.send_keys(Keys.ARROW_LEFT)
    wait.until(lambda _: element("lineup-live").get_attribute("textContent"))
    name = element("lineup-live").get_attribute("textContent").split(",")[0]
    strip.send_keys(Keys.ENTER)
    wait.until(lambda _: element("insp-name").text == name)
    calm = check_speed()
    clock.send_keys(Keys.END)
    assert calm < check_speed() <= 10
    track_width = clock.rect["width"]
    clock.send_keys(Keys.HOME)
    assert check_speed() == 0.00001 and clock.rect["width"] == track_width
    click("insp-expand")
    browser.find_element(By.CSS_SELECTOR, "#formation-history summary").click()
    wait.until(lambda _: element("history-step").is_displayed())
    element("history-step").send_keys(Keys.HOME)
    wait.until(lambda _: element("history-age").text == "0.000 Myr")
    parts = browser.find_elements(By.CSS_SELECTOR, ".comp-legend b")
    assert sum(int(p.text.rstrip("%")) for p in parts) == 100
    browser.find_element(By.CSS_SELECTOR, "#formation-history summary").click()
    browser.find_element(By.CSS_SELECTOR, "#light-heat summary").click()
    element("emissivity").send_keys(Keys.HOME)
    wait.until(
        lambda _: (
            element("bare-temp").text == element("layer-temp").text
            and "K" in element("bare-temp").text
        )
    )
    assert "NaN" not in element("inspector-card").text
    key(Keys.ESCAPE)
    wait.until(lambda _: not element("inspector-card").is_displayed())
    assert check_speed() == 100
    print(
        "Speed controls, follow and release, layout, history and thermal balance passed"
    )

    viewport(1200, 810)
    element("clock-speed-slider").send_keys(Keys.HOME)
    open_controls("tab-run")
    click("btn-rogue-planet")
    click("encounter-follow-btn")
    wait.until(lambda _: element("insp-name").text == "Rogue Intruder")
    assert element("insp-orbit").text == "—"
    assert not element("insp-hz-badge").is_displayed()
    assert not element("error-banner").is_displayed()
    print("Rogue inspection passed")
    viewport(844, 390)
    ActionChains(browser).send_keys("d").perform()
    wait.until(lambda _: element("system-lab").is_displayed())
    # Exercise the app's device-loss handler without resetting real hardware.
    js(
        "window.dispatchEvent(new CustomEvent('accreto-device-lost', {detail: 'Test reset'}))"
    )
    wait.until(lambda _: element("error-banner").is_displayed())
    assert not element("system-lab").is_displayed()
    assert browser.switch_to.active_element.id == element("error-reload").id
    click("error-reload")
    wait.until(lambda _: element("stamp-age").text not in ("", "0.00 Myr"))
    browser.get(base + "physics#benchmark")
    assert js("""
        return document.getElementById("benchmark") !== null &&
            [...document.querySelectorAll('a[href^="#"]')].every(
                a => document.getElementById(a.hash.slice(1)));
    """), "Missing article anchor"
    print("Device-loss recovery and physics article links passed")

    viewport(1240, 800)
    browser.get(base)
    wait.until(lambda _: element("stamp-age").text not in ("", "0.00 Myr"))
    assert element("formation-model").get_property("value") == "kanagawa"
    element("clock-speed-slider").send_keys(Keys.END)
    wait.until(lambda _: float(element("stamp-age").text.split()[0]) >= 6.0)
    click("clock-play-btn")
    ActionChains(browser).send_keys("d").perform()
    wait.until(
        expected.element_to_be_clickable((By.CSS_SELECTOR, "#discovery-targets button"))
    ).click()
    wait.until(lambda _: element("inspector-card").is_displayed())
    if not element("formation-history").is_displayed():
        click("insp-expand")
    browser.find_element(By.CSS_SELECTOR, "#formation-history summary").click()
    wait.until(lambda _: element("history-events").is_displayed())
    events = Select(element("history-events"))
    for milestone, detail in [
        ("Envelope crossover", "gas envelope"),
        ("Gas giant threshold", "30%"),
    ]:
        matches = [option for option in events.options if milestone in option.text]
        assert len(matches) == 1, (
            milestone,
            [option.text for option in events.options],
        )
        events.select_by_value(matches[0].get_attribute("value"))
        wait.until(lambda _, detail=detail: detail in element("history-note").text)
    click("history-full")
    wait.until(lambda _: element("reel-time").text == "Gas giant threshold")
    assert "30%" in element("reel-note").text
    viewport(390, 844)
    assert js("return getComputedStyle(document.querySelector('#gpu-canvas')).transform === 'none'")
    viewport(1240, 800)
    click("reel-close")
    assert "30%" in element("history-note").text
    print("Solar analog envelope crossover and giant classification passed")
    browser.get(base + "?scenario=solar-analog&seed=20260101&view=analysis")
    wait.until(lambda _: element("analysis").is_displayed())
    element("analysis-speed").send_keys(Keys.END)
    wait.until(lambda _: len(Select(element("analysis-body")).options) >= 3)
    click("analysis-play")
    selector = Select(element("analysis-body"))
    selector.select_by_index(2)
    selected = selector.first_selected_option.text.split(" · ")[0]
    assert "Range " in element("analysis-elements").text
    click("analysis-follow")
    wait.until(lambda _: element("insp-name").text == selected)
    assert check_speed() <= 10
    key(Keys.ESCAPE)
    wait.until(lambda _: check_speed() == 100)
    ActionChains(browser).send_keys("x").perform()
    wait.until(lambda _: element("analysis").is_displayed())
    click("analysis-back")
    assert not element("analysis").is_displayed()
    print("Analysis, linked selection, keyboard, speed restoration and layouts passed")

    # This seed has a growing gas giant, a resolved impact and close passes.
    browser.get(base + "?scenario=solar-analog&seed=20260101&physics=2&age=5.00")
    wait.until(lambda _: element("stamp-age").text == "5.00 Myr" and
               element("clock-play-btn").get_attribute("aria-label") == "Resume simulation")
    original = (element("stamp-age").text, element("stamp-orbits").text, check_speed())
    open_controls()
    count = int(element("replay-count").text)
    assert 2 <= count <= 48
    click("history-open")
    wait.until(lambda _: element("reel-current").text == "5.000 Myr")
    final = element("reel-readout").text
    assert "Temperature" in final and "Gas" in element("reel-mixture").text
    body = Select(element("reel-body"))
    first = body.first_selected_option.get_attribute("value")
    body.select_by_index(1)
    wait.until(lambda _: element("reel-readout").text != final)
    body.select_by_value(first)
    wait.until(lambda _: element("reel-readout").text == final)
    element("reel-step").send_keys(Keys.HOME)
    wait.until(lambda _: element("reel-time").text == "Seed formed")
    assert element("reel-current").text == "0.000 Myr"
    assert element("reel-readout").text != final
    click("reel-next")
    wait.until(lambda _: element("reel-time").text == "First disk gas captured")
    click("reel-prev")
    wait.until(lambda _: element("reel-time").text == "Seed formed")
    Select(element("reel-rate")).select_by_value("2")
    click("reel-play")
    wait.until(lambda _: int(element("reel-step").get_attribute("value")) >= 2)
    click("reel-play")
    assert element("reel-play").get_attribute("aria-label") == "Play"
    hit = next(row for row in element("reel-list").find_elements(By.TAG_NAME, "button")
               if "Impact" in row.text)
    hit.click()
    wait.until(lambda _: "Replay this impact" in element("reel-link").text)
    click("reel-link")
    wait.until(lambda _: "Impact" in element("reel-title").text)
    assert "Illustrated aftermath" in element("reel-caption").text
    click("reel-jump")
    wait.until(lambda _: element("reel-current").text == "Contact")
    assert "0 s" in element("reel-time").text
    assert "km/s" in element("reel-readout").text
    element("reel-step").send_keys(Keys.END)
    wait.until(lambda _: element("reel-time").text == "Illustrated aftermath")
    element("reel-step").send_keys(Keys.HOME)
    wait.until(lambda _: element("reel-current").text == "Approach")
    element("reel-step").send_keys(Keys.SPACE)
    wait.until(lambda _: element("reel-play").get_attribute("aria-label") == "Pause")
    element("reel-step").send_keys(Keys.SPACE)
    wait.until(lambda _: element("reel-play").get_attribute("aria-label") == "Play")
    for kind in ["impact", "pass"]:
        Select(element("reel-filter")).select_by_value(kind)
        wait.until(lambda _, k=kind: ("Impact" if k == "impact" else "Close pass") in element("reel-title").text)
        rows = element("reel-list").find_elements(By.TAG_NAME, "button")
        assert rows
        rows[-1].click()
        assert rows[-1].get_attribute("aria-current") == "true"
        click("reel-jump")
        wait.until(lambda _, k=kind: element("reel-current").text == ("Closest" if k == "pass" else "Contact"))
    assert "Closest sample" in element("reel-readout").text
    for width, height in [(390, 844), (320, 568), (844, 390), (1280, 800)]:
        viewport(width, height)
        for tab in ["reel-history", "reel-encounters"]:
            click(tab)
            assert js("""
                const dlg = document.querySelector('#chronicle');
                return dlg.scrollWidth <= innerWidth && dlg.scrollHeight <= innerHeight &&
                  document.querySelector('#reel-stage').clientHeight > 95 &&
                  ['close','step','play','details'].every(k => {
                    const r = document.getElementById('reel-' + k).getBoundingClientRect();
                    return r.x >= 0 && r.right <= innerWidth && r.bottom <= innerHeight;
                  });
            """), (width, height, tab)
    key(Keys.ESCAPE)
    wait.until(lambda _: not element("chronicle").is_displayed())
    assert original == (element("stamp-age").text, element("stamp-orbits").text, check_speed())
    assert element("clock-play-btn").get_attribute("aria-label") == "Resume simulation"
    open_controls()
    click("replays-open")
    assert len(element("reel-list").find_elements(By.TAG_NAME, "button")) == count
    click("reel-close")
    click("clock-play-btn")
    wait.until(lambda _: element("stamp-age").text != original[0])
    open_controls()
    click("history-open")
    click("reel-close")
    assert element("clock-play-btn").get_attribute("aria-label") == "Pause simulation"
    print("Planet histories, cross-linked impacts, close passes, playback controls, layouts and clock preservation passed")

    # Use an exact replay point so changes to either clock are detectable.
    browser.get(base + "?scenario=solar-analog&seed=20260101&age=2.50")
    wait.until(
        lambda _: (
            element("stamp-age").text == "2.50 Myr"
            and element("clock-play-btn").get_attribute("aria-label")
            == "Resume simulation"
        )
    )
    original = (element("stamp-age").text, element("stamp-orbits").text, check_speed())
    open_controls()
    click("flow-btn")
    wait.until(lambda _: "M⊕/Myr" in element("flow-rate").text)
    assert "AU" in element("flow-snow").text
    initial_radius = element("flow-radius").text
    element("flow-face").send_keys(Keys.END)
    wait.until(lambda _: element("flow-radius").text != initial_radius)
    assert (
        element("flow-face").get_attribute("aria-valuetext")
        == element("flow-radius").text
    )
    open_controls()
    click("orrery-btn")
    wait.until(lambda _: "km/s" in element("orbit-speed").text)
    assert element("stamp-age").text == original[0]
    assert element("stamp-epoch").text == "Formation held"
    start = element("orbit-elapsed").text
    wait.until(lambda _: element("orbit-elapsed").text != start)
    target = Select(element("orbit-body"))
    target.select_by_index(0)
    wait.until(
        lambda _: (
            element("orbit-period").text and "NaN" not in element("orbit-period").text
        )
    )
    before = target.first_selected_option.text
    assert float(element("orbit-near").text.split()[0]) <= float(
        element("orbit-far").text.split()[0]
    )
    click("orbit-lap")
    wait.until(lambda _: "One orbit in" in element("orbit-status").text)
    assert element("clock-play-btn").get_attribute("aria-label") == "Resume simulation"
    assert before == target.first_selected_option.text
    assert element("stamp-age").text == original[0]
    for width, height in [(320, 568), (390, 844), (844, 390), (1200, 810)]:
        viewport(width, height)
        assert js("""
            const panel = document.getElementById("orrery-panel");
            const box = panel.getBoundingClientRect();
            return panel.scrollWidth <= panel.clientWidth && box.left >= 0 &&
                box.right <= innerWidth && box.bottom <= innerHeight;
        """), (width, height)
        assert "NaN" not in element("epoch-stamp").text
    open_controls()
    click("formation-btn")
    wait.until(lambda _: element("stamp-orbits").text == original[1])
    assert original == (
        element("stamp-age").text,
        element("stamp-orbits").text,
        check_speed(),
    )
    assert element("clock-play-btn").get_attribute("aria-label") == "Resume simulation"
    open_controls()
    click("orrery-btn")
    key(Keys.ESCAPE)
    wait.until(lambda _: not element("orrery-panel").is_displayed())
    assert element("stamp-age").text == original[0]
    click("clock-play-btn")
    wait.until(lambda _: element("stamp-age").text != original[0])
    assert not element("error-banner").is_displayed()
    print("Pebble flow, orbital turn, clock isolation and return to formation passed")

    # A short disk lifetime exercises the transition in an ordinary browser run.
    browser.get(
        base
        + "?scenario=solar-analog&seed=20260101&lt=1.5&view=analysis&model=moderate&fine=1"
    )
    wait.until(lambda _: element("analysis").is_displayed())
    assert "since gas cutoff" not in element("analysis-time").text
    assert "Moderate + inertia" in element("analysis-system").text
    assert "Fine steps" not in element("analysis-system").text
    assert element("formation-study").get_attribute("href").endswith("/balance#physics")
    assert element("late-orbits").get_property("value") == "fine"
    element("analysis-speed").send_keys(Keys.END)
    wait.until(lambda _: "since gas cutoff" in element("analysis-time").text)
    click("analysis-play")
    viewport(320, 640)
    assert js("return arguments[0].scrollWidth <= innerWidth", element("analysis"))
    viewport(1200, 800)
    late = element("analysis-time").text
    assert "Fine steps" in element("analysis-system").text
    click("analysis-back")
    browser.find_element(By.CSS_SELECTOR, '[popovertarget="epoch-guide"]').click()
    wait.until(lambda _: element("stage-late").is_displayed())
    assert js("return document.getElementById('epoch-guide').getBoundingClientRect().left < 40")
    assert element("stage-late").text + " since gas cutoff" in late
    assert int(element("stage-impacts").text) >= 0
    assert int(element("stage-star-lost").text) >= 0
    assert int(element("stage-ejected").text) >= 0
    assert element("stage-orbits").text.removesuffix(" yr") + " orbital yr" in late
    assert not element("error-banner").is_displayed()
    print("Post-gas clocks, collision count and mobile layout passed", late)

    # A published replay with fourteen planets exercises both lineup layouts.
    browser.get(base + "?scenario=discovery&seed=189000001&model=ring&age=5.55&view=analysis&physics=2")
    wait.until(lambda _: element("analysis-play").get_attribute("aria-label") == "Resume simulation")
    assert element("analysis-time").text.startswith("5.55 Myr · 78.0 orbital yr")
    assert element("physics-version").get_property("value") == "2"
    click("analysis-back")
    assert check_speed() == 0.3
    ActionChains(browser).send_keys("v").perform()
    wait.until(lambda _: element("lineup-ref-btn").get_attribute("aria-pressed") == "true")
    open_controls("tab-system")
    click("save-poster-btn")
    poster = wait.until(lambda _: next(downloads.glob("accreto-discovery-*.png"), None))
    wait.until(lambda _: poster.stat().st_size > 10000)
    header = poster.read_bytes()[:24]
    assert header.startswith(b"\x89PNG\r\n\x1a\n")
    assert int.from_bytes(header[16:20]) == 1600 and int.from_bytes(header[20:24]) == 540
    print("Research replay, Solar System overlay and portrait export passed")

    browser.get(base + "balance")
    wait.until(lambda _: element("compare").is_displayed())
    for width in [1200, 320]:
        viewport(width, 720)
        for metric in ["early", "late", "inner", "pebbles"]:
            Select(element("metric")).select_by_value(metric)
            assert len(element("bars").find_elements(By.TAG_NAME, "i")) == 12
            assert js("return document.documentElement.scrollWidth <= innerWidth")
        assert "14.53" in element("bars").text
        assert "Median Earth masses" in element("scale").text
    print("Migration and dust comparison passed at desktop and mobile widths")

    viewport(1200, 810)
    browser.get(base + "?seed=20260103&physics=42")
    wait.until(lambda _: element("error-banner").is_displayed())
    assert element("error-title").text == "Unsupported physics version"
    click("error-reload")
    wait.until(lambda _: browser.current_url == base and element("stamp-age").text not in ("", "0.00 Myr"))
    assert element("physics-version").get_property("value") == "2"
    assert element("formation-model").get_property("value") == "kanagawa"

    def share_seed():
        # Capture the real share action without overwriting the user's clipboard.
        open_controls("tab-system")
        js("""
            window.sharedSeed = null;
            Object.defineProperty(navigator, 'clipboard', {
              configurable: true, value: {writeText: async url => { window.sharedSeed = url; }}
            });
        """)
        click("share-seed-btn")
        url = wait.until(lambda _: js("return window.sharedSeed"))
        assert "age" not in parse_qs(urlsplit(url).query)
        return url

    # A single disk separates the two isolation rules at the same age.
    link = base + "?scenario=solar-analog&seed=20260103"
    for version, impacts in [("1", "3"), ("2", "4")]:
        browser.get(link + "&age=5")
        wait.until(lambda _: element("stamp-age").text == "5.00 Myr" and
                   element("clock-play-btn").get_attribute("aria-label") == "Resume simulation")
        open_controls("tab-run")
        click("open-compare")
        click("pin-system")
        wait.until(lambda _: element("compare-rows").is_displayed())
        imp_val = next(
            row.find_elements(By.TAG_NAME, "td")[0].text
            for row in element("compare-rows").find_elements(By.TAG_NAME, "tr")
            if row.find_element(By.TAG_NAME, "th").text == "Impacts"
        )
        assert imp_val == impacts, (version, imp_val, impacts)
        key(Keys.ESCAPE)
        open_controls("tab-disk")
        assert Select(element("formation-model")).first_selected_option.get_attribute("value") == "standard"
        picker = Select(element("physics-version"))
        assert picker.first_selected_option.get_attribute("value") == version
        if version == "1":
            picker.select_by_value("2")
            assert parse_qs(urlsplit(share_seed()).query)["physics"] == ["1"]
            open_controls("tab-disk")
            click("discard-config")
            assert picker.first_selected_option.get_attribute("value") == "1"
            picker.select_by_value("2")
            click("apply-reseed-btn")
            wait.until(lambda _: element("replay-count").get_property("textContent") == "0")
            link = share_seed()
            assert parse_qs(urlsplit(link).query) == {
                "scenario": ["solar-analog"], "seed": ["20260103"], "physics": ["2"]
            }
        else:
            viewport(390, 844)
            assert js("const el = document.getElementById('physics-version');"
                      "return el.getBoundingClientRect().right <= innerWidth && el.clientWidth > 0")
    print("Versioned sharing, draft changes, legacy and current impacts and invalid versions passed")

    # Verify Setup (P) cancel does not mutate the live simulation and bare-seed replay preserves model.
    viewport(1240, 800)
    browser.get(base + "?scenario=solar-analog&seed=20260101&model=kanagawa&physics=2")
    wait.until(lambda _: element("stamp-age").text not in ("", "0.00 Myr"))
    open_controls("tab-disk")
    assert element("metallicity-readout").text == "1.15 Z☉"
    Select(element("formation-model")).select_by_value("annulus")
    assert element("formation-study").get_attribute("href").endswith("/growth")
    click("discard-config")
    assert Select(element("formation-model")).first_selected_option.get_attribute("value") == "kanagawa"
    open_controls("tab-run")
    click("open-setup")
    wait.until(lambda _: element("setup-dialog").is_displayed())
    Select(element("setup-scenario")).select_by_value("circumbinary")
    click("setup-close")
    wait.until(lambda _: not element("setup-dialog").is_displayed())
    assert Select(element("scenario-select")).first_selected_option.get_attribute("value") == "solar-analog"
    open_controls("tab-run")
    seed_box = element("seed-input")
    seed_box.clear()
    seed_box.send_keys("20260102")
    click("seed-load-btn")
    wait.until(lambda _: element("seed-input").get_property("value") == "20260102")
    assert Select(element("formation-model")).first_selected_option.get_attribute("value") == "kanagawa"
    fresh_share = share_seed()
    assert parse_qs(urlsplit(fresh_share).query)["model"] == ["kanagawa"]
    print("Setup cancel isolation, Disk tab compact readout, and bare-seed model retention passed")

    # Verify Parallel Batch Runner (/batch) on desktop and mobile widths.
    browser.get(base + "batch")
    wait.until(lambda _: element("batch-run-btn").is_displayed())
    assert js("return getComputedStyle(document.querySelector('.batch-overrides')).borderLeftWidth") == "0px"
    assert element("batch-age").get_attribute("max") == "500"
    Select(element("batch-count")).select_by_value("4")
    age_input = element("batch-age")
    age_input.clear()
    age_input.send_keys("3.0")
    click("batch-run-btn")
    wait.until(lambda _: element("sum-done").text == "4 / 4")
    assert element("batch-csv-btn").is_enabled()
    for width, height in [(1240, 800), (390, 844)]:
        viewport(width, height)
        assert js("return document.documentElement.scrollWidth <= innerWidth"), (width, height)
    print("Parallel Batch Runner execution and responsive layout passed")


if __name__ == "__main__":
    options = webdriver.FirefoxOptions()
    options.enable_bidi = True
    options.set_preference("privacy.donottrackheader.enabled", True)
    base = sys.argv[1].rstrip("/") + "/" if len(sys.argv) > 1 else "http://127.0.0.1:8787/"
    with TemporaryDirectory() as downloads:
        options.set_preference("browser.download.folderList", 2)
        options.set_preference("browser.download.dir", downloads)
        options.set_preference("browser.helperApps.neverAsk.saveToDisk", "image/png")
        with webdriver.Firefox(options=options) as driver:
            check(driver, base, Path(downloads))
