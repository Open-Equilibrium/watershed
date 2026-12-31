import unittest
from pathlib import Path
from scripts import code_comments as comments


class CodeComments(unittest.TestCase):
    def test_product_sources_are_comment_free(self):
        self.assertEqual(comments.repository_comments(Path.cwd()), [])
