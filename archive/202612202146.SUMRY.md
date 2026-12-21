[commit]: # 'fb9ff9717c1a579056a1b195ddb336c2ad8512cf'

Features:

- (build): add patch release and formatting commands
- (segments): add hybrid sentence and pause streaming segmenter with overlay fade
- (models): add hosted onnx language selector and remove whisper references
- (asr): replace whisper-rs with sherpa-onnx streaming pipeline
- (core): add sherpa-onnx streaming runtime and benchmark cli
- (ui): integrate shared motion, morph, and updater toast systems
- (test): consolidate test suites under vitest, playwright and pytest (#6)
- (core): update scrybe error handling through inbound
- (overlay): add reset-to-default footer action
- (audio): properly discover audio devices on linux
- (ui): refine new design some more
- (ui): overhaul settings page
- (ui): overhaul overlay page
- (ui): update motion timings and css tweaks
- (ui): refresh ui design language
- (build): add simple makefile so workflows are easier
- (audio): support better speech detection and background filtering
- (subtitle): support text outlines and canvas based text renderer

Fixes:

- (ci): use native package build shells and verify macos architectures
- (ci): avoid incomplete sherpa native library caches
- (screenshots): handle exited macos process groups
- (models): make corrupted artifact test deterministic
- (audio): ignore non-fatal cpal stream notifications
- (packaging): finish the pnpm 12 migration
- (ci): update utils and clean up publish workflow
- (ci): use visual studio 2022 for cuda builds
- (test): await screenshot helper shutdown
- (build): support clean sveltekit checkouts
- (ui): dont lock up if audio devices aren&#39;t responsive
- (overlay): preserve caption counters in thin outlines
- (ui): websocket no longer panics on test expiry
- (ui): clean up drawer layout on home page
- (ui): drawer being open no longer causes ui to freeze
- (linux): apply NVIDIA Wayland startup workaround
- (linux): restore native window chrome interaction
- (settings): remove live preview
- (overlay): clarify OBS browser source setup

Misc:

- (format): normalize prettier formatting
- (ci): remove temporary onnx cutover workflow
- (ci): restore cross-platform onnx validation
- (packaging): remove windows cuda redist and verify static cpu binary
- (core): tune sherpa-onnx streaming defaults and add benchmark script
- (deps): update utils to e1b3f66
- (deps): update utils to d961ac1
- (deps): update utils to 7295e00
- (deps): update utils to 516e143
- (deps): update utils to b606001
- (deps): update utils and updater tests
- (deps): update scrybe dependencies
- (deps): update utils to 8f24dd0
- (deps): update utils to c0ce1f3
- (deps): update utils to 490b00b
- (deps): update utils to 09654a8
- (deps): update utils to 85d2028
- (deps): update utils to 9157723
- (deps): update utils to dbaa282
- (deps): update utils to e82401c
- (deps): update utils to 6dcf692
- (deps): update utils to f629065
- (deps): update utils to 2d77d37
- (deps): update utils to b8857d8
- (deps): update utils to e7a9ff6
- (deps): update utils to c3b8057
- (deps): update utils to 6c09fe8
- (build): add screenshot helper
- (deps): update utils to 2fbbceb
- (deps): track utils main
- feat: add shared internal starter interface
- (ui): clean up lint and format warnings
- (overlay): update the default values for overlay
- (updater): version bump 0.2.16
- (deps): update deps
