import unittest

from src.gtk4 import theme


class ThemeTests(unittest.TestCase):
    def test_both_palettes_cover_every_token_the_stylesheet_uses(self):
        with open(theme.STYLE_PATH, encoding="utf-8") as f:
            used = theme.tokens_used(f.read())
        self.assertTrue(used)
        self.assertEqual(used - set(theme.LIGHT), set())
        self.assertEqual(used - set(theme.DARK), set())
        self.assertEqual(set(theme.LIGHT), set(theme.DARK))

    def test_build_css_substitutes_everything(self):
        light, dark = theme.build_css(False), theme.build_css(True)
        for css in (light, dark):
            self.assertNotIn("$", css)
        self.assertIn("#F7F7F5", light)
        self.assertIn("#18181B", dark)
        self.assertNotEqual(light, dark)


if __name__ == "__main__":
    unittest.main()
