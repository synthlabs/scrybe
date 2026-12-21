"""Home drawer disclosure motion checks in WebKit."""
import pytest

pytestmark = pytest.mark.webkit
CASES = [
    ("home", "en", 1300, 900, 16, False),
    ("home", "ru", 880, 560, 16, False),
    ("home", "en", 1300, 900, 16, True),
]

def script():
    return """void (async () => {
        const options = window.motionCase;
        try {
            const {inspectWebKitCase} = await import('/tests/support/browser/webkit-probes.ts');
            window.motionProbeResult = JSON.stringify(await inspectWebKitCase(options));
        } catch (error) {
            window.motionProbeResult = JSON.stringify({id:options.id, options, errors:[String(error)], stack:error.stack});
        }
    })()"""

@pytest.mark.parametrize("scope,locale,width,height,font,reduced", CASES)
def test_disclosure_motion(webview, scope, locale, width, height, font, reduced):
    options = dict(id=0, scope=scope, locale=locale, width=width, height=height, font=font, reduced=reduced)
    webview.run(options, script(), "overlay", "/")
