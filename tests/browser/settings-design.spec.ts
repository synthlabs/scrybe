import assert from "node:assert/strict";
import { writeFile } from "node:fs/promises";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { test, until, type BrowserApp } from "../support/browser/fixtures";
test.use({ tauriScenario: "settings" });

async function settingsChecks(app: BrowserApp) {
    const { evaluate, cdp, viewport, key, click, errors, artifacts } = app;

    const contrastReport = async (name: string) => {
        const samples = await evaluate<
            { text: string; ratio: number; required: number }[]
        >(`(() => {
            const ctx = document.createElement('canvas').getContext('2d', {willReadFrequently:true});
            const rgba = color => { ctx.clearRect(0,0,1,1); ctx.fillStyle=color; ctx.fillRect(0,0,1,1); return [...ctx.getImageData(0,0,1,1).data]; };
            const blend = (fg,bg) => fg.slice(0,3).map((channel,i) => channel*fg[3]/255+bg[i]*(1-fg[3]/255));
            const luminance = rgb => rgb.map(c => { c/=255; return c<=.04045 ? c/12.92 : ((c+.055)/1.055)**2.4; }).reduce((sum,c,i) => sum+c*[.2126,.7152,.0722][i],0);
            return [...document.querySelectorAll('body *')].flatMap(el => {
                const text = [...el.childNodes].filter(n => n.nodeType===Node.TEXT_NODE).map(n => n.textContent).join('').trim();
                const r = el.getBoundingClientRect();
                if (!text || !r.width || !r.height || r.top>=innerHeight || r.bottom<=0 || r.left>=innerWidth || el.closest('[inert], [aria-hidden="true"], :disabled, .sr-only, script, style')) return [];
                const chain=[]; for(let parent=el;parent;parent=parent.parentElement) chain.unshift(parent);
                if(chain.some(parent => +getComputedStyle(parent).opacity<1)) return [];
                const style=getComputedStyle(el);
                const bg=chain.reduce((color,parent) => blend(rgba(getComputedStyle(parent).backgroundColor),color),[255,255,255]);
                const a=luminance(blend(rgba(style.color),bg)), b=luminance(bg);
                return [{text:text.slice(0,100),ratio:(Math.max(a,b)+.05)/(Math.min(a,b)+.05),required:parseFloat(style.fontSize)>=24 || (+style.fontWeight>=700 && parseFloat(style.fontSize)>=18.6667) ? 3 : 4.5}];
            });
        })()`);
        await writeFile(
            join(artifacts, `${name}-contrast.json`),
            JSON.stringify(samples, null, 2),
        );
        assert.deepEqual(
            samples.filter((sample) => sample.ratio < sample.required),
            [],
            name,
        );
    };
    await evaluate(
        `document.body.innerHTML='<button id="keyboard-check">Check</button>';window.keyboardClicks=0;document.querySelector('button').onclick=()=>window.keyboardClicks++;document.querySelector('button').focus()`,
    );
    await key("Enter");
    await key(" ");
    assert.equal(
        await evaluate("window.keyboardClicks"),
        2,
        "Keyboard fixture did not activate a native button",
    );
    await viewport(1300, 900);
    async function initialize() {
        await until(
            () =>
                evaluate(
                    `document.querySelector('[data-settings-editor]') !== null`,
                ),
            "Settings did not render",
        );
        await evaluate(`(async()=>{
            window.fixtureStates=await import('/src/lib/stores/state.svelte.ts');
            window.settingsModule=await import('/src/lib/stores/settings-editor.svelte.ts');
            if(window.applied) window.fixtureStates.app_state.obj=window.applied;
            else {
                window.fixtureStates.app_state.obj.model_source={kind:'managed',language:'en'};
                window.fixtureStates.app_state.obj.model_path='/data/models/transcription/packs/en/nemotron-en-0.6b-160ms-int8-2026-01';
            }
            window.fixtureStates.internal_state.obj.asr_runtime={
                status:'ready',
                provider:'cpu',
                model_name:'Nemotron Speech Streaming 0.6B (160ms INT8)',
                model_version:'2026-01',
                model_id:'nemotron-en-0.6b-160ms-int8',
                reason:''
            };
            for(const state of Object.values(window.fixtureStates)) state.ready=true;
        })()`);
        await delay(250);
    }
    async function reload() {
        const previous = await evaluate("window.fixtureBoot");
        await app.page.reload();
        await until(async () => {
            const boot = await evaluate("window.fixtureBoot");
            return typeof boot === "number" && boot !== previous;
        }, "Page did not reload");
        await initialize();
    }
    const input = async (value: string) => {
        await evaluate(
            `(()=>{const field=document.querySelector('#settings-search');field.value=${JSON.stringify(value)};field.dispatchEvent(new Event('input',{bubbles:true}));})()`,
        );
        await delay(250);
    };
    const editor = (expression: string) =>
        evaluate(`window.settingsModule.settings_editor.${expression}`);
    const navigate = async (path: string) => {
        await evaluate(`document.querySelector('a[href="${path}"]').click()`);
        await until(
            async () =>
                await evaluate(
                    `location.pathname === ${JSON.stringify(path)} && Boolean(document.querySelector('a[href="/settings"]'))`,
                ),
            "Navigation did not finish: " + path,
        );
    };
    const applied = (expression: string) =>
        evaluate(`window.fixtureStates.app_state.obj.${expression}`);
    const clickControl = async (selector: string) => {
        await evaluate(
            `document.querySelector(${JSON.stringify(selector)})?.scrollIntoView({block:'center'})`,
        );
        await click(selector);
    };
    const layoutCheck = async (name: string) => {
        const report = await evaluate(
            `({width:innerWidth,scrollWidth:document.documentElement.scrollWidth,bodyWidth:document.body.scrollWidth,footer:document.querySelector('footer').getBoundingClientRect().toJSON(),footerPosition:getComputedStyle(document.querySelector('footer')).position,editorWidth:document.querySelector('[data-settings-editor]').clientWidth,editorScrollWidth:document.querySelector('[data-settings-editor]').scrollWidth})`,
        );
        assert(
            report.scrollWidth <= report.width + 1,
            name + " document overflow",
        );
        assert(report.bodyWidth <= report.width + 1, name + " body overflow");
        assert(
            report.editorScrollWidth <= report.editorWidth + 1,
            name + " Settings content overflow: " + JSON.stringify(report),
        );
        assert(
            report.footerPosition !== "sticky" ||
                report.footer.height < 0.4 * (await evaluate("innerHeight")),
            name + " sticky footer obscures content",
        );
        assert(
            report.footer.left >= -1 && report.footer.right <= report.width + 1,
            name + " footer overflow",
        );
        await app.save(name, report);
    };

    return {
        initialize,
        reload,
        input,
        editor,
        navigate,
        applied,
        clickControl,
        layoutCheck,
        contrastReport,
    };
}
test("Settings defaults, drafts, models, audio devices and recovery", async ({
    app,
}) => {
    const { evaluate, cdp, viewport, key, click, errors, artifacts } = app;

    const {
        initialize,
        reload,
        input,
        editor,
        navigate,
        applied,
        clickControl,
        layoutCheck,
        contrastReport,
    } = await settingsChecks(app);
    await app.page.goto("/settings");
    await initialize();
    assert.equal(await editor("dirty"), false);
    assert.equal(
        await evaluate(`document.querySelector('#settings-apply').disabled`),
        true,
    );
    assert.equal(
        await evaluate(
            `document.querySelector('#settings-audio-advanced').getAttribute('aria-expanded')`,
        ),
        "false",
    );
    assert.equal(await evaluate(`document.querySelector('#translate')`), null);

    await contrastReport("default");
    await layoutCheck("default");

    await input("pause_ms");
    assert(
        await evaluate(
            `!!document.querySelector('[data-settings-control="pause-ms"]')`,
        ),
    );
    assert.equal(
        await evaluate(
            `document.querySelectorAll('[data-settings-control]').length`,
        ),
        1,
    );
    await input("no-such-setting-xyz");
    assert(
        await evaluate(
            `!!document.querySelector('[data-settings-no-results]')`,
        ),
    );
    await input("");
    assert.equal(
        await evaluate(
            `document.querySelector('#settings-audio-advanced').getAttribute('aria-expanded')`,
        ),
        "false",
    );
    await clickControl("#settings-segmentation-responsive");
    assert.equal(await editor("values.segmentation.pause_ms"), 700);
    assert.equal(await editor("values.segmentation.max_segment_s"), 20);
    await navigate("/overlay");
    await navigate("/settings");
    assert.equal(await editor("values.segmentation.pause_ms"), 700);
    await clickControl("#settings-discard");
    assert.equal(await editor("dirty"), false);
    await editor(
        "edit({...window.settingsModule.settings_editor.values,segmentation:{...window.settingsModule.settings_editor.values.segmentation,pause_ms:700}})",
    );
    await evaluate(
        `window.fixtureStates.internal_state.obj.transcribe_running=true`,
    );
    assert.equal(await editor("requires_stop"), false);
    await clickControl("#settings-apply");
    await until(() => editor("busy === false"), "Apply did not finish");
    assert.equal(await applied("segmentation.pause_ms"), 700);
    await editor(
        'edit({...window.settingsModule.settings_editor.values,current_device:{id:"mic-0",name:"Studio Microphone"}})',
    );
    assert.equal(await editor("requires_stop"), true);
    assert.equal(
        await evaluate(`document.querySelector('#settings-apply').disabled`),
        true,
    );
    await evaluate(
        `window.fixtureStates.internal_state.obj.transcribe_running=false`,
    );
    await clickControl("#settings-discard");
    // Managed English is active by default: model name & version show, folder picker & path box stay hidden.
    assert(
        await evaluate(
            `document.querySelector('[data-settings-active-model]')?.textContent.includes('Nemotron')`,
        ),
    );
    assert(
        await evaluate(
            `document.querySelector('[data-settings-active-model-version]')?.textContent.includes('2026-01')`,
        ),
    );
    assert.equal(
        await evaluate(`document.querySelector('#settings-choose-file')`),
        null,
    );
    assert.equal(
        await evaluate(`document.querySelector('#settings-copy-path')`),
        null,
    );

    // Switching to uncached Russian shows pending download card, live download+install progress in Model card, and generic footer status.
    await clickControl("#settings-model-ru");
    assert.equal(await editor("model.kind"), "managed");
    assert.equal(await editor("model.language"), "ru");
    assert.equal(await editor("dirty"), true);
    assert(
        await evaluate(
            `document.querySelector('[data-model-status]')?.textContent.includes('Ready to download Russian')`,
        ),
    );
    assert.equal(
        await evaluate(`document.querySelector('[data-model-cached-badge]')`),
        null,
    );
    await evaluate(`window.deferApply=true`);
    await clickControl("#settings-apply");
    await until(
        () => evaluate('typeof window.finishApply === "function"'),
        "Russian apply did not defer",
    );
    assert(
        await evaluate(
            `document.querySelector('[data-model-progress]')?.getAttribute('data-stage') === 'downloading'`,
        ),
    );
    assert(
        await evaluate(
            `document.querySelector('[data-model-progress-readout]')?.textContent.includes('42%') && document.querySelector('[data-model-progress-readout]')?.textContent.includes('18.4 / 44.0 MB')`,
        ),
    );
    // Wait past ApplyStatus's 300ms spinner delay and verify footer stays generic ("Applying settings…").
    await delay(350);
    assert(
        await evaluate(
            `document.querySelector('[data-apply-status-label]')?.textContent.includes('Applying settings')`,
        ),
    );
    assert(
        !(await evaluate(
            `document.querySelector('[data-apply-status-label]')?.textContent.includes('Downloading')`,
        )),
    );
    await evaluate(
        `window.finishApply();window.deferApply=false;window.finishApply=null`,
    );
    await until(() => editor("busy === false"), "Russian apply did not finish");
    assert.equal(await applied("model_source.kind"), "managed");
    assert.equal(await applied("model_source.language"), "ru");
    assert(
        await evaluate(
            `document.querySelector('[data-settings-active-model]')?.textContent.includes('T-One')`,
        ),
    );

    // Selecting already-cached English shows the local cache badge before Apply.
    await clickControl("#settings-model-en");
    assert(
        await evaluate(
            `document.querySelector('[data-model-cached-badge]')?.textContent.includes('Downloaded')`,
        ),
    );
    await clickControl("#settings-discard");

    // Startup download progress renders directly in the Model card when active.
    await evaluate(
        `window.sendFixtureEvent('model_progress',{origin:'startup',target:{kind:'managed',language:'ru'},stage:'installing',model_name:'T-One Russian CTC',downloaded_bytes:65,total_bytes:100,completed_files:2,total_files:3})`,
    );
    await until(
        () =>
            evaluate(
                `document.querySelector('[data-model-progress]')?.getAttribute('data-stage') === 'installing'`,
            ),
        "Startup install progress did not render",
    );
    assert(
        await evaluate(
            `document.querySelector('[data-model-progress-readout]')?.textContent.includes('65%')`,
        ),
    );
    await evaluate(`window.sendFixtureEvent('model_progress', null)`);
    await until(
        () =>
            evaluate(
                `document.querySelector('[data-model-progress]') === null`,
            ),
        "Startup progress did not clear",
    );

    // Switching to Custom reveals folder picker and requires choosing a folder before enabling Apply.
    await clickControl("#settings-model-custom");
    assert.equal(await editor("dirty"), false);
    assert(
        await evaluate(
            `!!document.querySelector('[data-settings-custom-hint]')`,
        ),
    );
    await evaluate(`window.fixtureFile='/models/ru-zipformer'`);
    await clickControl("#settings-choose-file");
    assert.equal(await editor("model.kind"), "custom");
    assert.equal(await editor("model.path"), "/models/ru-zipformer");
    assert.equal(await applied("model_source.kind"), "managed");
    await editor(
        "edit({...window.settingsModule.settings_editor.values,segmentation:{...window.settingsModule.settings_editor.values.segmentation,pause_ms:1400}})",
    );
    // Model load error renders inside the Model card (not duplicated in the settings footer).
    await evaluate(
        `window.fixtureFailure='apply_settings';window.fixtureErrorKind='model_load'`,
    );
    await clickControl("#settings-apply");
    await until(() => editor("busy === false"), "Failed apply did not finish");
    assert.equal(await editor("dirty"), true);
    assert.equal(await applied("segmentation.pause_ms"), 700);
    assert.equal(await applied("model_source.kind"), "managed");
    assert(await evaluate(`!!document.querySelector('[data-model-error]')`));
    assert.equal(
        await evaluate(`document.querySelector('[data-settings-error]')`),
        null,
    );
    // Non-model error renders in the settings footer (not in the Model card).
    await evaluate(`window.fixtureErrorKind='save'`);
    await clickControl("#settings-apply");
    await until(() => editor("busy === false"), "Save failure did not finish");
    assert(await evaluate(`!!document.querySelector('[data-settings-error]')`));
    assert.equal(
        await evaluate(`document.querySelector('[data-model-error]')`),
        null,
    );
    await evaluate(
        `window.fixtureFailure=null;window.fixtureErrorKind=null;window.deferApply=true`,
    );
    await clickControl("#settings-apply");
    await until(
        () => evaluate('typeof window.finishApply === "function"'),
        "Apply did not defer",
    );
    assert.equal(
        await evaluate(`document.querySelector('#settings-discard').disabled`),
        true,
    );
    assert.equal(
        await evaluate(
            `document.querySelector('header button[aria-label="Start"]').disabled`,
        ),
        true,
    );
    await evaluate(
        `window.fixtureStates.app_state.obj.sidebar_open=false; window.fixtureStates.app_state.obj.overlay_config.style.font_size=77;window.finishApply();window.deferApply=false`,
    );
    await until(() => editor("busy === false"), "Apply did not finish");
    assert.equal(await applied("model_source.kind"), "custom");
    assert.equal(await applied("model_path"), "/models/ru-zipformer");
    assert.equal(await applied("segmentation.pause_ms"), 1400);
    assert.equal(await applied("overlay_config.style.font_size"), 77);
    assert.equal(await editor("dirty"), false);
    await editor(
        'edit({...window.settingsModule.settings_editor.values,current_device:{id:"mic-0",name:"Studio Microphone"},segmentation:{...window.settingsModule.settings_editor.values.segmentation,pause_ms:2200}})',
    );
    await editor('chooseModel({kind:"custom",path:"/models/nemotron-80ms"})');
    assert.equal(
        await evaluate(
            `document.querySelector('[data-sidebar="header"] h1').textContent.trim()`,
        ),
        "Settings",
    );
    assert.equal(
        await evaluate(
            `document.querySelector('.settings-footer .footer-commit-actions #settings-reset')?.getAttribute('aria-label')`,
        ),
        "Reset Advanced Settings",
    );
    await clickControl("#settings-reset");
    assert.equal(await editor("values.current_device.id"), "mic-0");
    assert.equal(await editor("model.path"), "/models/nemotron-80ms");
    assert.equal(await editor("values.segmentation.pause_ms"), 1000);
    await clickControl("#settings-discard");
    await editor(
        "edit({...window.settingsModule.settings_editor.values,segmentation:{...window.settingsModule.settings_editor.values.segmentation,pause_ms:1900}})",
    );
    await reload();
    assert.equal(await editor("values.segmentation.pause_ms"), 1400);
    assert.equal(await editor("dirty"), false);
    await evaluate(`window.fixtureFile='/models/nemotron-80ms'`);
    await clickControl("#settings-choose-file");
    assert.equal(await editor("model.path"), "/models/nemotron-80ms");
    await clickControl("#settings-copy-path");
    assert.equal(
        await evaluate("window.fixtureClipboard"),
        "/models/nemotron-80ms",
    );
    await clickControl("#settings-discard");
    await clickControl("#device-select");
    await until(
        async () =>
            await evaluate(
                `Boolean(document.querySelector('.settings-device-menu [role="option"]'))`,
            ),
        "Device choices missing",
    );
    assert(
        await evaluate(
            `document.querySelector('.settings-device-menu').textContent.includes('Microphones & Inputs')`,
        ),
    );
    assert(
        await evaluate(
            `document.querySelector('.settings-device-menu').textContent.includes('Computer Audio')`,
        ),
    );
    await app.page
        .getByRole("option", { name: /^System Default Computer Audio/ })
        .click();
    await until(
        async () =>
            (await editor("values.current_device.id")) === "default:output",
        "Output default was not selected",
    );
    assert.equal(await editor("dirty"), true);
    assert.deepEqual(
        await evaluate(
            "Object.keys(window.settingsModule.settings_editor.values.current_device).sort()",
        ),
        ["id", "name"],
    );
    await clickControl("#device-select");
    await key("End");
    await evaluate(
        `window.menuScroll=document.querySelector('.settings-device-menu [data-select-viewport]').scrollTop;window.menuFocus=document.activeElement.id;window.fixtureDevices.push({id:'hotplug',name:'New USB Microphone',kind:'input',is_default:false});`,
    );
    await until(
        async () =>
            await evaluate(
                `document.querySelector('.settings-device-menu')?.textContent.includes('New USB Microphone')`,
            ),
        "Automatic device refresh did not run",
    );
    assert.equal(await editor("values.current_device.id"), "default:output");
    assert.equal(await editor("dirty"), true);
    assert.equal(
        await evaluate(`document.activeElement.id`),
        await evaluate(`window.menuFocus`),
    );
    assert.equal(
        await evaluate(
            `document.querySelector('.settings-device-menu [data-select-viewport]').scrollTop`,
        ),
        await evaluate(`window.menuScroll`),
    );
    await key("Escape");
    await clickControl("#device-select");
    await key("n");
    await key("Enter");
    assert.equal(
        await editor("values.current_device.id"),
        "hotplug",
        "Typeahead must use the visible device name",
    );
    await clickControl("#settings-discard");
    await evaluate(
        `window.fixtureStates.internal_state.obj.transcribe_starting=true`,
    );
    await until(
        async () =>
            await evaluate(
                `Boolean(document.querySelector('button[aria-label="Cancel"]'))`,
            ),
        "Capture startup has no cancellation action",
    );
    await clickControl('button[aria-label="Cancel"]');
    assert.equal(
        await evaluate(
            `window.fixtureStates.internal_state.obj.transcribe_starting`,
        ),
        false,
    );
    await evaluate(
        `window.fixtureStates.internal_state.obj.active_transcription_run_id='new';window.sendFixtureEvent('audio_capture_failed',{run_id:'old',device_id:'mic-0',error:{kind:'device_unavailable',details:'stale audio failure'}})`,
    );
    assert(
        !(await evaluate(
            `document.body.textContent.includes('Captions stopped because')`,
        )),
    );
    await evaluate(
        `window.fixtureStates.internal_state.obj.active_transcription_run_id=null;window.sendFixtureEvent('audio_capture_failed',{run_id:'new',device_id:'mic-0',error:{kind:'device_unavailable',details:'device disconnected'}})`,
    );
    await until(
        async () =>
            await evaluate(
                `document.body.textContent.includes('Captions stopped because')`,
            ),
        "Capture failure was not explained",
    );
    await evaluate(
        `Array.from(document.querySelectorAll('[data-inbound-toast] button')).find(button=>button.textContent.trim()==='Dismiss').click()`,
    );
    await until(
        async () =>
            await evaluate(
                `document.querySelectorAll('[data-inbound-toast]').length===0`,
            ),
        "Capture failure notification did not dismiss",
    );
    for (const [width, height] of [
        [1300, 900],
        [880, 560],
        [390, 600],
    ] as const) {
        await viewport(width, height);
        await input("");
        await evaluate(
            `document.querySelector('#device-select').scrollIntoView({block:'center'});document.querySelector('#device-select').focus()`,
        );
        await key("ArrowDown");
        await delay(200);
        const menu = await evaluate(`(()=>{
            const content=document.querySelector('.settings-device-menu'), view=content?.querySelector('[data-select-viewport]');
            if(!content || !view)return null;
            return {rect:content.getBoundingClientRect().toJSON(),viewportHeight:view.clientHeight,scrollHeight:view.scrollHeight,contentOverflow:getComputedStyle(content).overflowY,pageWidth:document.documentElement.scrollWidth};
        })()`);
        assert(menu, "Device menu opened");
        assert(
            menu.rect.top >= -1 && menu.rect.bottom <= height + 1,
            "Device menu stays inside viewport",
        );
        assert(
            menu.scrollHeight > menu.viewportHeight,
            "Long device list scrolls",
        );
        assert.equal(menu.contentOverflow, "hidden");
        assert(
            menu.pageWidth <= width + 1,
            "Device menu adds no page overflow",
        );
        await key("End");
        await delay(100);
        assert(
            await evaluate(
                `document.querySelector('.settings-device-menu [data-select-viewport]').scrollTop>0`,
            ),
            "End scrolls to last device",
        );

        await key("Escape");
        assert.equal(
            await evaluate("document.activeElement.id"),
            "device-select",
        );
        await layoutCheck("devices-" + width);
    }
    await viewport(1300, 900);
    await evaluate(`window.fixtureFailure='get_audio_devices'`);
    await clickControl("#settings-refresh-devices");
    assert(
        await evaluate(
            `document.querySelector('[data-settings-section="audio"]').textContent.includes('Could not load audio sources')`,
        ),
    );
    await evaluate(`window.fixtureFailure=null;window.fixtureDevices=[]`);
    await clickControl("#settings-refresh-devices");
    await editor(
        'edit({...window.settingsModule.settings_editor.values,current_device:{id:"missing",name:"Disconnected microphone"}})',
    );
    assert(
        await evaluate(
            `document.querySelector('[data-settings-section="audio"]').textContent.includes('unavailable')`,
        ),
    );
    await editor(
        'edit({...window.settingsModule.settings_editor.values,current_device:{id:"alsa:null",name:"Legacy ALSA source"}})',
    );
    assert(
        await evaluate(
            `document.querySelector('[data-settings-section="audio"]').textContent.includes('no longer supported')`,
        ),
    );
    assert.equal(await editor("values.current_device.id"), "alsa:null");
    await clickControl("#settings-discard");
    assert.deepEqual(errors, []);
});
for (const [locale, width, height, font, reduced] of [
    ["en", 1300, 900, 16, false],
    ["ru", 880, 650, 16, false],
    ["en", 390, 650, 16, false],
    ["ru", 320, 650, 32, true],
] as const) {
    test(
        "Settings layout/search " +
            locale +
            " " +
            width +
            "x" +
            height +
            " font " +
            font +
            " reduced " +
            reduced,
        async ({ app }) => {
            const { evaluate, cdp, viewport, key, click, errors, artifacts } =
                app;

            const {
                initialize,
                reload,
                input,
                clickControl,
                layoutCheck,
                contrastReport,
            } = await settingsChecks(app);
            await app.page.goto("/settings");
            await initialize();
            await evaluate(
                "window.applied = JSON.parse(JSON.stringify(window.fixtureStates.app_state.obj)); window.applied.sidebar_open=false;window.applied.segmentation.pause_ms=700;window.applied.model_source={kind:'managed',language:'en'};window.applied.model_path='/data/models/transcription/packs/en/nemotron-en-0.6b-160ms-int8-2026-01';window.applied.overlay_config.style.font_size=77;localStorage.setItem('fixture-settings',JSON.stringify(window.applied));",
            );
            await evaluate(
                `localStorage.setItem('PARAGLIDE_LOCALE',${JSON.stringify(locale)})`,
            );
            await reload();
            await viewport(width, height);
            await evaluate(
                `document.documentElement.style.fontSize='${font}px'`,
            );
            await cdp("Emulation.setEmulatedMedia", {
                features: [
                    {
                        name: "prefers-reduced-motion",
                        value: reduced ? "reduce" : "no-preference",
                    },
                ],
            });
            await clickControl("#settings-audio-advanced");
            await layoutCheck(locale + "-" + width + "-advanced");
            await contrastReport(locale + "-" + width + "-advanced");
            await input(locale === "ru" ? "модель" : "model_path");
            assert.equal(
                await evaluate(
                    `document.querySelectorAll('[data-settings-control]').length`,
                ),
                1,
            );
            await layoutCheck(locale + "-" + width + "-search");
            await input("");
            if (reduced)
                assert(
                    await evaluate(
                        `parseFloat(getComputedStyle(document.querySelector('#settings-audio-advanced [data-disclosure-chevron]')).transitionDuration)<0.01`,
                    ),
                );
        },
    );
}
