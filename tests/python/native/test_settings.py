"""The authored native persistence workflow in a synthetic profile."""
import time
import pytest
from tests.support.python.processes import save
pytestmark = pytest.mark.native

def test_settings_drafts_persistence_and_legacy_migration(native_app, asr_model, artifacts):
    app = native_app
    initial = app.initial
    initial["whisper_params"] = {"language": {"obsolete": True}, "toggles": {"translate": [True], "token_timestamps": True}}
    initial["advanced_settings"] = {"hallucination_protection_enabled": True, "vad_sensitivity": "strict"}
    initial["overlay_config"]["style"]["font_size"] = 77
    save(app.store, {"app_state": initial})
    def activate(labels, role=None, index=0):
        app.activate(labels, role, index)
        time.sleep(0.35)
    def start():
        app.start()
        activate(["Settings", "Настройки"], "link")
        app.wait(lambda: app.find(["Reset Advanced Settings", "Сбросить дополнительные настройки"]), "Settings did not load")
    saved = lambda: app.state()["app_state"]
    start()
    state = saved()
    assert state["segmentation"] == {
        "break_on_sentences": True,
        "pause_ms": 1000,
        "max_segment_s": 45,
        "max_segment_words": 0,
    }
    assert "audio_segment_size" not in state
    assert "whisper_params" not in state
    assert "advanced_settings" not in state
    assert state["overlay_config"]["style"] == initial["overlay_config"]["style"]
    assert state["model_path"] == asr_model
    app.stop_app()
    save(artifacts / "result.json", {"passed": True})
