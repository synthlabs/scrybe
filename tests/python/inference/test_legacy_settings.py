import pytest
from tests.support.python.inference import transcribe
from tests.support.python.processes import ROOT
pytestmark = pytest.mark.inference

def test_legacy_expected_json_and_detected_language(artifacts, whisper_model):
    result = transcribe(artifacts, whisper_model, ROOT / "fixtures/transcription/basic_en_short.wav",
                        ["--expected", ROOT / "fixtures/transcription/basic_en_short.expected.json"])
    assert result["comparison"]["passed"], result["comparison"]
    assert result["items"] and all(item["detected_language"] == "en" for item in result["items"]), result["items"]
