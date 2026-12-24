const translateStub = `
    window.fixtureTranslate = window.fixtureTranslate || (() => {
        const digest = 'a'.repeat(64);
        const models = [
            { id: 'mozilla-v3.0-eng-rus', pair: { source: 'eng', target: 'rus' }, version: '3.0', architecture: 'base', catalogSha256: digest, downloadBytes: '35000000', installedBytes: '43000000' },
            { id: 'mozilla-v3.1-rus-eng', pair: { source: 'rus', target: 'eng' }, version: '3.1', architecture: 'base-memory', catalogSha256: digest, downloadBytes: '21000000', installedBytes: '26000000' },
        ];
        return {
            revision: 1,
            modelsRevision: 1,
            phase: 'ready',
            error: null,
            catalog: { refreshing: false, catalog: { sha256: digest, models, licenseUrl: 'https://models.jerod.me/licenses', licenseSha256: digest, recordsUrl: 'https://models.jerod.me/records', recordsSha256: digest, retrievedAt: '2026-12-01T00:00:00Z' }, freshness: 'fresh', error: null },
            inventory: [],
            installation: null,
            recovery: { rolledBack: [], cleanedUp: [], warnings: [], installerBusy: false },
            workload: { queuedRequests: 0, runningRequests: 0, cachedResults: 0, residentModels: [] },
        };
    })();
    const translateSnapshot = () => ({
        revision: String(window.fixtureTranslate.revision),
        modelsRevision: String(window.fixtureTranslate.modelsRevision),
        phase: window.fixtureTranslate.phase,
        error: window.fixtureTranslate.error,
        catalog: structuredClone(window.fixtureTranslate.catalog),
        installation: structuredClone(window.fixtureTranslate.installation),
        recovery: structuredClone(window.fixtureTranslate.recovery),
        workload: structuredClone(window.fixtureTranslate.workload),
    });
    const handleTranslateCommand = (command, args, emit) => {
        if (!command.startsWith('plugin:translate|')) return undefined;
        const name = command.slice('plugin:translate|'.length);
        const t = window.fixtureTranslate;
        if (name === 'status' || name === 'retry_initialize' || name === 'resume') {
            if (name === 'resume') { t.phase = 'ready'; t.revision++; }
            return translateSnapshot();
        }
        if (name === 'release') { t.phase = 'paused'; t.revision++; return translateSnapshot(); }
        if (name === 'catalog' || name === 'refresh_catalog') return structuredClone(t.catalog);
        if (name === 'inventory') return structuredClone(t.inventory);
        if (name === 'plan_install') {
            const pair = args.pair;
            const model = t.catalog.catalog.models.find(m => m.pair.source === pair.source && m.pair.target === pair.target);
            return { pair, catalogSha256: model.catalogSha256, modelId: model.id, model: structuredClone(model) };
        }
        if (name === 'start_install') {
            const plan = args.plan;
            const model = structuredClone(plan.model);
            const installation = {
                id: 'install-' + (++t.revision),
                model,
                progress: { phase: 'completed', filename: null, fileIndex: 2, fileCount: 2, attempt: 1, maxAttempts: 3, fileDownloadBytes: model.downloadBytes, fileDownloadTotal: model.downloadBytes, completedDownloadBytes: model.downloadBytes, downloadTotal: model.downloadBytes, fileInstalledBytes: model.installedBytes, fileInstalledTotal: model.installedBytes, completedInstalledBytes: model.installedBytes, installedTotal: model.installedBytes, reusedBytes: '0', networkBytes: model.downloadBytes, detail: null },
                finished: true,
                result: { status: 'installed', model, cleanupWarnings: [] },
                error: null,
            };
            t.installation = installation;
            t.inventory = [
                ...t.inventory.filter(e => !(e.pair?.source === model.pair.source && e.pair?.target === model.pair.target)),
                { directory: model.pair.source + '-' + model.pair.target, pair: structuredClone(model.pair), state: 'present_unverified', installed: model, matchesCurrentCatalog: true, detail: null },
            ];
            t.modelsRevision++;
            const snap = translateSnapshot();
            emit?.('translate://state-changed', snap);
            emit?.('translate://models-changed', snap.modelsRevision);
            return structuredClone(installation);
        }
        if (name === 'installation') return structuredClone(t.installation);
        if (name === 'cancel_install') return null;
        if (name === 'verify_model') {
            const entry = t.inventory.find(e => e.pair?.source === args.pair.source && e.pair?.target === args.pair.target);
            return structuredClone(entry?.installed ?? null);
        }
        if (name === 'remove_model') {
            const before = t.inventory.length;
            t.inventory = t.inventory.filter(e => !(e.pair?.source === args.pair.source && e.pair?.target === args.pair.target));
            t.revision++; t.modelsRevision++;
            const snap = translateSnapshot();
            emit?.('translate://state-changed', snap);
            emit?.('translate://models-changed', snap.modelsRevision);
            return t.inventory.length < before;
        }
        if (name === 'discard_downloads') return false;
        return null;
    };
`;

export const tauriSources = {
    home: `
        ${translateStub}
        const callbacks = new Map(), listeners = new Map(); let callbackId = 0;
        window.fixtureCalls = [];
        window.sendFixtureEvent = (name, payload) => { for (const [handler, event] of listeners) if (event === name) callbacks.get(handler)?.({ event: name, id: handler, payload }); };
        window.__TAURI_INTERNALS__ = {
            metadata: { currentWindow: { label: 'main' }, currentWebview: { label: 'main' } },
            transformCallback(callback) { callbacks.set(++callbackId, callback); return callbackId; },
            unregisterCallback(id) { callbacks.delete(id); },
            async invoke(command, args) {
                window.fixtureCalls.push(command);
                if (command === window.fixtureFailure) throw new Error('Fixture diagnostic <private>');
                const translated = handleTranslateCommand(command, args, window.sendFixtureEvent);
                if (translated !== undefined) return translated;
                if (command === 'plugin:event|listen') { listeners.set(args.handler, args.event); return args.handler; }
                if (command === 'plugin:event|unlisten') { listeners.delete(args.eventId); return null; }
                if (command === 'start_transcribe') window.fixtureStates.internal_state.obj.transcribe_running = true;
                if (command === 'stop_transcribe') window.fixtureStates.internal_state.obj.transcribe_running = false;
                if (command === 'plugin:updater|check') return null;
                if (command === 'plugin:inbound|captured_errors') return [];
                if (command === 'plugin:inbound|capabilities') return {has_config:true};
                if (command === 'plugin:inbound|preview_system') return {os:'fixture',arch:'x86_64',locale:'en'};
                if (command === 'plugin:inbound|preview_build') return {app_version:'test',app_commit:'fixture',build_time:'1'};
                if (command === 'plugin:inbound|preview_log_tail') return {exists:true,byte_count:10,preview_text:'Fixture log',gzipped_size:20};
                if (command === 'plugin:inbound|preview_config') return '{}';
                if (command === 'get_audio_devices' || command === 'get_audio_formats' || command === 'get_models') return [];
                return null;
            }
        };
        window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
        if (!localStorage.getItem('PARAGLIDE_LOCALE')) localStorage.setItem('PARAGLIDE_LOCALE', 'en');
    `,
    settings: `
        ${translateStub}
        const callbacks = new Map(), listeners = new Map(); let sequence = 0;
        window.fixtureBoot = Math.random(); window.calls = []; window.applied = JSON.parse(localStorage.getItem('fixture-settings') || 'null');
        window.fixtureDevices = Array.from({length: 45}, (_,index) => ({id:'mic-'+index,name:index === 0 ? 'Studio Microphone' : 'Audio source '+index+' - long USB audio device name',kind:index < 25 ? 'input' : 'output',is_default:false}));
        window.fixtureDevices.unshift({id:'',name:'Studio Microphone',kind:'input',is_default:true},{id:'default:output',name:'Speakers',kind:'output',is_default:true});
        window.fixtureModels = [];
        window.fixtureCachedLanguages = [{language:'en',name:'Nemotron Speech Streaming 0.6B (160ms INT8)',version:'2026-01'}];
        window.fixtureModelProgress = null;
        window.fixtureCachedTranslationModels = [];
        window.fixtureTranslationModelProgress = null;
        window.sendFixtureEvent = (name,payload) => { for(const [handler,event] of listeners) if(event===name) callbacks.get(handler)?.({event:name,id:handler,payload}); };
        window.__TAURI_INTERNALS__ = {
            metadata:{currentWindow:{label:'main'},currentWebview:{label:'main'}},
            transformCallback(callback){callbacks.set(++sequence,callback);return sequence;},
            unregisterCallback(id){callbacks.delete(id);},
            async invoke(command,args){
                window.calls.push({command,args});
                if(command === window.fixtureFailure) throw {kind:window.fixtureErrorKind || 'model_load',details:'Fixture failure'};
                const translated = handleTranslateCommand(command, args, window.sendFixtureEvent);
                if(translated !== undefined) return translated;
                if(command === 'plugin:event|listen'){listeners.set(args.handler,args.event);return args.handler;}
                if(command === 'plugin:event|unlisten'){listeners.delete(args.eventId);return null;}
                if(command === 'plugin:updater|check') return null;
                if(command === 'plugin:inbound|captured_errors') return [];
                if(command === 'get_audio_devices') return window.fixtureDevices;
                if(command === 'get_model_status') return {cached_languages:structuredClone(window.fixtureCachedLanguages),active_progress:structuredClone(window.fixtureModelProgress),cached_translation_models:structuredClone(window.fixtureCachedTranslationModels),active_translation_progress:structuredClone(window.fixtureTranslationModelProgress)};
                if(command === 'plugin:dialog|open') return window.fixtureFile ?? '/models/nemotron-160ms';
                if(command === 'apply_settings'){
                    const selection=args.request.model;
                    const emitProgress=(payload)=>{window.fixtureModelProgress=payload;window.sendFixtureEvent('model_progress',payload);};
                    const emitTranslationProgress=(payload)=>{window.fixtureTranslationModelProgress=payload;window.sendFixtureEvent('translation_model_progress',payload);};
                    if(selection?.kind==='managed'){
                        const name=selection.language==='ru' ? 'T-One Russian CTC' : 'Nemotron Speech Streaming 0.6B (160ms INT8)';
                        emitProgress({origin:'apply',target:selection,stage:'downloading',model_name:name,downloaded_bytes:19293798,total_bytes:46137344,completed_files:1,total_files:3});
                    } else if(selection?.kind==='custom'){
                        emitProgress({origin:'apply',target:selection,stage:'loading',model_name:selection.path.split(/[\\\\/]/).at(-1) || 'custom',downloaded_bytes:0,total_bytes:0,completed_files:0,total_files:0});
                    }
                    const current = window.fixtureStates.app_state.obj;
                    const nextSource = selection?.kind==='managed' ? {kind:'managed',language:selection.language} : selection?.kind==='custom' ? {kind:'custom'} : current.model_source;
                    const targetLang = args.request.values?.translation?.target_language ?? null;
                    const sourceLang = nextSource.kind==='managed' ? (nextSource.language==='ru' ? 'rus' : 'eng') : (targetLang==='rus' ? 'eng' : 'rus');
                    const needsPair = targetLang && targetLang !== sourceLang ? {source:sourceLang,target:targetLang} : null;
                    const alreadyCached = needsPair && window.fixtureCachedTranslationModels.some(entry=>entry.source===needsPair.source && entry.target===needsPair.target);
                    if(needsPair && !alreadyCached){
                        emitTranslationProgress({origin:'apply',source:needsPair.source,target:needsPair.target,stage:'downloading',model_name:'mozilla-v3.0-'+needsPair.source+'-'+needsPair.target,downloaded_bytes:17500000,total_bytes:35000000,completed_files:1,total_files:3});
                    }
                    if(window.deferApply) await new Promise(resolve=>window.finishApply=resolve);
                    let model_source = JSON.parse(JSON.stringify(current.model_source));
                    let path = current.model_path;
                    if(selection?.kind==='managed'){
                        model_source={kind:'managed',language:selection.language};
                        path=selection.language==='ru' ? '/data/models/transcription/packs/ru/t-one-ru-ctc-2026-01' : '/data/models/transcription/packs/en/nemotron-en-0.6b-160ms-int8-2026-01';
                        window.fixtureStates.internal_state.obj.asr_runtime = selection.language==='ru'
                            ? {status:'ready',provider:'cpu',model_name:'T-One Russian CTC',model_version:'2026-01',model_id:'t-one-ru-ctc',reason:''}
                            : {status:'ready',provider:'cpu',model_name:'Nemotron Speech Streaming 0.6B (160ms INT8)',model_version:'2026-01',model_id:'nemotron-en-0.6b-160ms-int8',reason:''};
                        if(!window.fixtureCachedLanguages.some(entry=>entry.language===selection.language)){
                            window.fixtureCachedLanguages.push({language:selection.language,name:window.fixtureStates.internal_state.obj.asr_runtime.model_name,version:'2026-01'});
                        }
                    } else if(selection?.kind==='custom'){
                        model_source={kind:'custom'};
                        path=selection.path;
                        window.fixtureStates.internal_state.obj.asr_runtime = {status:'ready',provider:'cpu',model_name:selection.path.split(/[\\\\/]/).at(-1) || 'custom',model_version:'',model_id:'',reason:''};
                    }
                    if(needsPair){
                        const modelId='mozilla-v3.0-'+needsPair.source+'-'+needsPair.target;
                        if(!alreadyCached){
                            window.fixtureCachedTranslationModels.push({source:needsPair.source,target:needsPair.target,name:modelId,version:'3.0'});
                        }
                        window.fixtureStates.internal_state.obj.translation_runtime = {status:'ready',source_language:needsPair.source,target_language:needsPair.target,model_name:modelId,model_version:'3.0',model_id:modelId,reason:''};
                    } else if(targetLang && targetLang === sourceLang){
                        window.fixtureStates.internal_state.obj.translation_runtime = {status:'same_language',source_language:sourceLang,target_language:targetLang,model_name:'',model_version:'',model_id:'',reason:''};
                    } else {
                        window.fixtureStates.internal_state.obj.translation_runtime = {status:'disabled',source_language:null,target_language:null,model_name:'',model_version:'',model_id:'',reason:''};
                    }
                    emitProgress(null);
                    emitTranslationProgress(null);
                    const snapshot={values:structuredClone(args.request.values),model_source,model_path:path};
                    window.applied={...JSON.parse(JSON.stringify(current)),...snapshot.values,model_source,model_path:path};
                    window.fixtureStates.app_state.obj=structuredClone(window.applied);
                    localStorage.setItem('fixture-settings',JSON.stringify(window.applied));
                    return snapshot;
                }
                if(command === 'update_state'){
                    const state = args.state;
                    const store = window.fixtureStates.app_state;
                    if (state.baseRevision !== (store.revision ?? 0))
                        return {status:'stale',snapshot:{revision:store.revision ?? 0,value:JSON.parse(JSON.stringify(store.obj))}};
                    if (state.payload.kind !== 'full') throw new Error('Expected a full fixture state update');
                    store.obj = structuredClone(state.payload.value);
                    store.revision = state.baseRevision + 1;
                    return {status:'synced',revision:store.revision};
                }
                if(command === 'start_transcribe'){window.fixtureStates.internal_state.obj.transcribe_running=true;return null;}
                if(command === 'stop_transcribe'){window.fixtureStates.internal_state.obj.transcribe_running=false;window.fixtureStates.internal_state.obj.transcribe_starting=false;return null;}
                return null;
            }
        };
        window.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener(){}};
        Object.defineProperty(navigator,'clipboard',{value:{writeText:async text=>{window.fixtureClipboard=text;}}});
        if(!localStorage.getItem('PARAGLIDE_LOCALE')) localStorage.setItem('PARAGLIDE_LOCALE','en');
    `,
    overlay: `
        ${translateStub}
        const callbacks = new Map(); let sequence = 0;
        window.calls = []; window.applied = JSON.parse(localStorage.getItem('fixture-applied') || 'null');
        window.__TAURI_INTERNALS__ = {
            metadata: { currentWindow: { label: 'main' }, currentWebview: { label: 'main' } },
            transformCallback(callback) { callbacks.set(++sequence, callback); return sequence; },
            unregisterCallback(id) { callbacks.delete(id); },
            async invoke(command, args) {
                window.calls.push({ command, args });
                if (command === window.fixtureFailure) throw new Error('Test diagnostic');
                const translated = handleTranslateCommand(command, args);
                if (translated !== undefined) return translated;
                if (command === 'plugin:event|listen') return args.handler;
                if (command === 'plugin:updater|check') return null;
                if (command === 'plugin:inbound|captured_errors') return [];
                if (command === 'get_audio_devices' || command === 'get_audio_formats' || command === 'get_models') return [];
                if (command === 'update_state') {
                    const state = args.state;
                    const store = window.fixtureStates.app_state;
                    if (state.baseRevision !== (store.revision ?? 0))
                        return {status:'stale',snapshot:{revision:store.revision ?? 0,value:JSON.parse(JSON.stringify(store.obj))}};
                    if (state.payload.kind !== 'full') throw new Error('Expected a full fixture state update');
                    store.obj = structuredClone(state.payload.value);
                    store.revision = state.baseRevision + 1;
                    window.applied = structuredClone(state.payload.value); localStorage.setItem('fixture-applied', JSON.stringify(window.applied));
                    return {status:'synced',revision:store.revision};
                }
                if (command === 'start_overlay_test') {
                    const state = { id: 'test-' + Date.now(), config: args.config, text: args.text, started_at_ms: Date.now(), expires_at_ms: Date.now() + 60000, revision: 0 };
                    window.editorModule.overlay_test.obj = state;
                    return state;
                }
                if (command === 'update_overlay_test') {
                    const test = window.editorModule.overlay_test.obj;
                    if (test.id !== args.id || test.expires_at_ms <= Date.now() || args.revision <= test.revision) return false;
                    window.editorModule.overlay_test.obj = { ...test, config: args.config, text: args.text, revision: args.revision };
                    return true;
                }
                if (command === 'stop_overlay_test') { window.editorModule.overlay_test.obj = { id:'',config:null,text:'',started_at_ms:0,expires_at_ms:0,revision:0 }; return true; }
                return null;
            }
        };
        window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
        if (!localStorage.getItem('PARAGLIDE_LOCALE')) localStorage.setItem('PARAGLIDE_LOCALE','en');
        const NativeWebSocket = window.WebSocket;
        window.WebSocket = class extends NativeWebSocket {
            constructor(url) {
                if (url !== 'ws://localhost:3030/ws') { super(url); return; }
                return window.outputSocket = { send(value) { window.outputRequests = [...(window.outputRequests || []), JSON.parse(value)]; }, close() {} };
            }
        };
    `,
    inputLock: `
        ${translateStub}
        const callbacks = new Map(); let callbackId = 0;
        window.__TAURI_INTERNALS__ = {
            metadata: { currentWindow: { label: 'main' }, currentWebview: { label: 'main' } },
            transformCallback(callback) { callbacks.set(++callbackId, callback); return callbackId; },
            unregisterCallback(id) { callbacks.delete(id); },
            async invoke(command, args) {
                const translated = handleTranslateCommand(command, args);
                if (translated !== undefined) return translated;
                if (command === 'plugin:event|listen') return args.handler;
                if (['plugin:inbound|captured_errors', 'get_audio_devices', 'get_audio_formats', 'get_models'].includes(command)) return [];
                return null;
            }
        };
        window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
        localStorage.setItem('PARAGLIDE_LOCALE', 'en');
    `,
    session: `
        ${translateStub}
        const callbacks = new Map(), listeners = new Map(); let callbackId = 0;
        window.calls = []; window.starts = []; window.resetRevision = 0;
        window.fire = (event, payload) => { for (const handler of listeners.get(event) || []) callbacks.get(handler)?.({ event, payload }); };
        window.idle = () => { const state = window.states.internal_state.obj; state.transcribe_starting = false; state.transcribe_running = false; state.active_transcription_run_id = null; };
        window.completeStart = (index, error) => {
            const start = window.starts[index];
            if (!error) { window.states.internal_state.obj.transcribe_starting = false; window.states.internal_state.obj.transcribe_running = true; start.resolve(); }
            else { if (window.states.internal_state.obj.active_transcription_run_id === start.id) window.idle(); start.reject(error); }
        };
        window.__TAURI_INTERNALS__ = {
            metadata: { currentWindow: { label: 'main' }, currentWebview: { label: 'main' } },
            transformCallback(callback) { callbacks.set(++callbackId, callback); return callbackId; },
            unregisterCallback(id) { callbacks.delete(id); },
            async invoke(command, args) {
                window.calls.push(command);
                const translated = handleTranslateCommand(command, args, window.fire);
                if (translated !== undefined) return translated;
                if (command === 'plugin:event|listen') { listeners.set(args.event, [...(listeners.get(args.event) || []), args.handler]); return args.handler; }
                if (command === 'start_transcribe') {
                    const id = 'run-' + window.starts.length;
                    window.states.internal_state.obj.transcribe_starting = true;
                    window.states.internal_state.obj.active_transcription_run_id = id;
                    return new Promise((resolve, reject) => window.starts.push({ id, resolve, reject }));
                }
                if (command === 'stop_transcribe') { window.idle(); return; }
                if (command === 'new_session') {
                    window.idle();
                    window.states.audio_metrics.obj = structuredClone(window.defaults.DefaultAudioMetricsState);
                    window.states.gate_telemetry.obj = structuredClone(window.defaults.DefaultGateTelemetryState);
                    const reset = { revision: ++window.resetRevision };
                    window.fire('session_reset', reset);
                    return reset;
                }
                if (command === 'plugin:updater|check') return null;
                if (command === 'plugin:inbound|captured_errors') return [];
                if (command === 'get_audio_devices') return [];
                return null;
            }
        };
        window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
        localStorage.setItem('PARAGLIDE_LOCALE', 'en');
    `,
    inbound: `
        ${translateStub}
        const callbacks = new Map(), listeners = new Map(); let sequence = 0;
        window.fixtureBoot = Math.random();
        window.submissions=[]; window.nativeSequence=1;
        window.starts=[]; window.resetRevision=0;
        window.idleSession=()=>{const state=window.fixtureStates.internal_state.obj;state.transcribe_running=false;state.transcribe_starting=false;state.active_transcription_run_id=null;};
        window.completeStart=(index,error)=>{const start=window.starts[index];if(window.fixtureStates.internal_state.obj.active_transcription_run_id===start.id)window.idleSession();error?start.reject(error):start.resolve();};
        window.initialCapture={id:'1',error:{kind:'error',message:'Startup diagnostic',target:'startup',timestamp:'1'}}; window.calls = []; window.applied = JSON.parse(localStorage.getItem('fixture-settings') || 'null');
        window.fixtureDevices = Array.from({length: 45}, (_,index) => ({id:'mic-'+index,name:index === 0 ? 'Studio Microphone' : 'Audio source '+index+' - long USB audio device name',kind:index < 25 ? 'input' : 'output',is_default:false}));
        window.fixtureDevices.unshift({id:'',name:'Studio Microphone',kind:'input',is_default:true},{id:'default:output',name:'Speakers',kind:'output',is_default:true});
        window.fixtureModels = [];
        window.fixtureCachedLanguages = [{language:'en',name:'Nemotron Speech Streaming 0.6B (160ms INT8)',version:'2026-01'}];
        window.fixtureModelProgress = null;
        window.fixtureCachedTranslationModels = [];
        window.fixtureTranslationModelProgress = null;
        window.sendFixtureEvent = (name,payload) => { for(const [handler,event] of listeners) if(event===name) callbacks.get(handler)?.({event:name,id:handler,payload}); };
        window.__TAURI_INTERNALS__ = {
            metadata:{currentWindow:{label:'main'},currentWebview:{label:'main'}},
            transformCallback(callback){callbacks.set(++sequence,callback);return sequence;},
            unregisterCallback(id){callbacks.delete(id);},
            async invoke(command,args){
                window.calls.push({command,args});
                if(command === window.fixtureFailure) throw window.fixtureError ?? {kind:window.fixtureErrorKind || 'model_load',details:'Fixture failure'};
                const translated = handleTranslateCommand(command, args, window.sendFixtureEvent);
                if(translated !== undefined) return translated;
                if(command === 'plugin:event|listen'){listeners.set(args.handler,args.event);return args.handler;}
                if(command === 'plugin:event|unlisten'){listeners.delete(args.eventId);return null;}
                if(command === 'plugin:updater|check') return null;
                if(command === 'plugin:inbound|captured_errors') {
                    window.sendFixtureEvent('inbound://error-captured',window.initialCapture);
                    return [window.initialCapture];
                }
                if(command === 'plugin:inbound|capabilities') return {has_config:true};
                if(command === 'plugin:inbound|preview_system') return {os:'fixture',arch:'x86_64',locale:'en'};
                if(command === 'plugin:inbound|preview_build') return {app_version:'test',app_commit:'fixture',build_time:'1'};
                if(command === 'plugin:inbound|preview_log_tail') return {exists:true,byte_count:100,preview_text:'Fixture local diagnostics',gzipped_size:80};
                if(command === 'plugin:inbound|preview_config') return '{"safe":"fixture"}';
                if(command === 'plugin:inbound|submit') {
                    window.submissions.push(structuredClone(args.input));
                    if(window.failSubmit) throw new Error('Fixture submission unavailable');
                    return null;
                }
                if(command === 'plugin:log|log' && args.level===5 && args.keyValues?.['inbound.handled']!=='true') {
                    window.sendFixtureEvent('inbound://error-captured',{id:String(++window.nativeSequence),error:{kind:'error',message:args.message,target:'webview',timestamp:'1'}});
                }
                if(command === 'get_audio_devices') return window.fixtureDevices;
                if(command === 'get_model_status') return {cached_languages:structuredClone(window.fixtureCachedLanguages),active_progress:structuredClone(window.fixtureModelProgress),cached_translation_models:structuredClone(window.fixtureCachedTranslationModels),active_translation_progress:structuredClone(window.fixtureTranslationModelProgress)};
                if(command === 'plugin:dialog|open') return window.fixtureFile ?? '/models/nemotron-160ms';
                if(command === 'apply_settings'){
                    const selection=args.request.model;
                    const emitProgress=(payload)=>{window.fixtureModelProgress=payload;window.sendFixtureEvent('model_progress',payload);};
                    if(selection?.kind==='managed'){
                        const name=selection.language==='ru' ? 'T-One Russian CTC' : 'Nemotron Speech Streaming 0.6B (160ms INT8)';
                        emitProgress({origin:'apply',target:selection,stage:'downloading',model_name:name,downloaded_bytes:19293798,total_bytes:46137344,completed_files:1,total_files:3});
                    } else if(selection?.kind==='custom'){
                        emitProgress({origin:'apply',target:selection,stage:'loading',model_name:selection.path.split(/[\\\\/]/).at(-1) || 'custom',downloaded_bytes:0,total_bytes:0,completed_files:0,total_files:0});
                    }
                    if(window.deferApply) await new Promise(resolve=>window.finishApply=resolve);
                    const current = window.fixtureStates.app_state.obj;
                    let model_source = JSON.parse(JSON.stringify(current.model_source));
                    let path = current.model_path;
                    if(selection?.kind==='managed'){
                        model_source={kind:'managed',language:selection.language};
                        path=selection.language==='ru' ? '/data/models/transcription/packs/ru/t-one-ru-ctc-2026-01' : '/data/models/transcription/packs/en/nemotron-en-0.6b-160ms-int8-2026-01';
                        window.fixtureStates.internal_state.obj.asr_runtime = selection.language==='ru'
                            ? {status:'ready',provider:'cpu',model_name:'T-One Russian CTC',model_version:'2026-01',model_id:'t-one-ru-ctc',reason:''}
                            : {status:'ready',provider:'cpu',model_name:'Nemotron Speech Streaming 0.6B (160ms INT8)',model_version:'2026-01',model_id:'nemotron-en-0.6b-160ms-int8',reason:''};
                        if(!window.fixtureCachedLanguages.some(entry=>entry.language===selection.language)){
                            window.fixtureCachedLanguages.push({language:selection.language,name:window.fixtureStates.internal_state.obj.asr_runtime.model_name,version:'2026-01'});
                        }
                    } else if(selection?.kind==='custom'){
                        model_source={kind:'custom'};
                        path=selection.path;
                        window.fixtureStates.internal_state.obj.asr_runtime = {status:'ready',provider:'cpu',model_name:selection.path.split(/[\\\\/]/).at(-1) || 'custom',model_version:'',model_id:'',reason:''};
                    }
                    emitProgress(null);
                    const snapshot={values:structuredClone(args.request.values),model_source,model_path:path};
                    window.applied={...JSON.parse(JSON.stringify(current)),...snapshot.values,model_source,model_path:path};
                    window.fixtureStates.app_state.obj=structuredClone(window.applied);
                    localStorage.setItem('fixture-settings',JSON.stringify(window.applied));
                    return snapshot;
                }
                if(command === 'update_state'){
                    const state = args.state;
                    const store = window.fixtureStates.app_state;
                    if (state.baseRevision !== (store.revision ?? 0))
                        return {status:'stale',snapshot:{revision:store.revision ?? 0,value:JSON.parse(JSON.stringify(store.obj))}};
                    if (state.payload.kind !== 'full') throw new Error('Expected a full fixture state update');
                    store.obj = structuredClone(state.payload.value);
                    store.revision = state.baseRevision + 1;
                    return {status:'synced',revision:store.revision};
                }
                if(command === 'start_transcribe'){
                    const state=window.fixtureStates.internal_state.obj;
                    if(window.deferStart){const id='run-'+window.starts.length;state.transcribe_starting=true;state.active_transcription_run_id=id;return new Promise((resolve,reject)=>window.starts.push({id,resolve,reject}));}
                    state.transcribe_running=true;state.transcribe_starting=false;return null;
                }
                if(command === 'stop_transcribe'){window.idleSession();return null;}
                if(command === 'new_session'){window.idleSession();const reset={revision:++window.resetRevision};window.sendFixtureEvent('session_reset',reset);return reset;}
                return null;
            }
        };
        window.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener(){}};
        Object.defineProperty(navigator,'clipboard',{value:{writeText:async text=>{if(window.clipboardFailure)throw new Error('Clipboard fixture failure');window.fixtureClipboard=text;}}});
        if(!localStorage.getItem('PARAGLIDE_LOCALE')) localStorage.setItem('PARAGLIDE_LOCALE','en');
    `,
} as const;
export type TauriScenario = keyof typeof tauriSources;
