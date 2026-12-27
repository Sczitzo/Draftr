from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import update_speech_picks as usp

LIVE = usp.LIVE


def model(speed, **errors):
    return {"speed": speed, "errors": errors}


def entry(name, error, quant="Q8_0", spdx="mit", size=1000, ci=(0.9, 1.1)):
    row = {"dataset": "fleurs", "quant": quant, "language": "en", "err_pct": error,
           "ci95": [error * ci[0], error * ci[1]] if ci else [None, None]}
    return {"variant": name, "display_name": name, "license": {"spdx": spdx, "display": spdx},
            "downloads": [{"quant": "Q8_0", "size_bytes": size}], "accuracy_benchmarks": [row]}


class ChooseTests(unittest.TestCase):
    def test_a_tie_goes_to_the_quicker_model_and_live_words_get_a_place(self):
        models = {"fast": model(0.05, en=[4.1, 3.7, 4.5]), LIVE: model(0.08, en=[4.0, 3.6, 4.4])}
        self.assertEqual(usp.choose(models, "en"), {"everyday": "fast", "live": LIVE})

    def test_only_a_clearly_better_model_is_the_accurate_one(self):
        models = {"fast": model(0.05, en=[4.1, 3.7, 4.5]), "slow": model(0.5, en=[3.0, 2.7, 3.3])}
        self.assertEqual(usp.choose(models, "en")["accurate"], "slow")
        # The larger English test has to agree.
        self.assertNotIn("accurate", usp.choose(models, "en", {"fast": [1.6, 1.5, 1.7], "slow": [1.6, 1.5, 1.7]}))
        self.assertIn("accurate", usp.choose(models, "en", {"fast": [1.6, 1.5, 1.7], "slow": [1.3, 1.2, 1.4]}))
        models["slow"]["errors"]["en"] = [3.9, 3.5, 4.3]
        self.assertNotIn("accurate", usp.choose(models, "en"))

    def test_a_language_with_only_slow_models_still_gets_a_pick(self):
        models = {"fast": model(0.05, en=[4, 3, 5]), "slow": model(0.5, hi=[7, 6, 8]), "slower": model(0.4, hi=[18, 17, 20])}
        self.assertEqual(usp.choose(models, "hi"), {"everyday": "slow"})
        self.assertIsNone(usp.choose(models, "tr"))


class CatalogTests(unittest.TestCase):
    def test_scores_without_a_range_or_from_another_file_are_left_out(self):
        self.assertEqual(usp.errors(entry("a", 4.0))["en"][0], 4.0)
        self.assertEqual(usp.errors(entry("a", 4.0, ci=None)), {})
        self.assertEqual(usp.errors(entry("a", 4.0, quant="F16")), {})
        self.assertEqual(usp.errors({}), {})

    def test_whisper_shows_the_license_of_the_file_draftr_downloads(self):
        catalog = {variant: entry(variant, 4.0, spdx="apache-2.0") for variant, _, _ in usp.MODELS.values()}
        models = usp.build(catalog, "today")["models"]
        self.assertEqual({m["license"] for n, m in models.items() if n.startswith("whisper:")}, {"MIT"})
        self.assertEqual(models[LIVE]["license"], "apache-2.0")

    def test_only_a_better_model_that_may_ship_is_worth_a_look(self):
        data = {"models": {LIVE: model(0.05, en=[4.0, 3.6, 4.4])}, "picks": {"en": {"everyday": LIVE}}}
        catalog = {e["variant"]: e for e in (
            entry("good", 2.0), entry("same", 3.9), entry("closed", 2.0, spdx="other"),
            entry("not-for-business", 2.0, spdx="cc-by-nc-4.0"), entry("huge", 2.0, size=usp.MAX_BYTES + 1))}
        found = usp.worth_a_look(catalog, data)
        self.assertEqual(len(found), 1, found)
        self.assertTrue(found[0].startswith("good: en"))


if __name__ == "__main__":
    unittest.main()
