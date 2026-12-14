import unittest
from fractions import Fraction as F

from bsp_contact_audit import common_line, section, side_gap, verify_log


class ContactAudit(unittest.TestCase):
    def test_partial_wedge(self):
        first = [(0,0,0), (0,0,1), (3,0,1), (3,0,0)]
        second = [(1,F(1,32),0), (1,0,1), (4,0,1), (4,F(1,32),0)]
        self.assertEqual(side_gap(first, second), (F(1,32), 0))
        with self.assertRaisesRegex(ValueError, "overlap"):
            side_gap(first, [(x+2,y,z) for x,y,z in second])

    def test_partial_overlap_and_near_miss(self):
        def face(a, b, y):
            return [(a, y, 0), (b, y, 0), (b, y, 1)]

        faces = [face(0, 3, 0), face(4, 1, 0)] * 2
        self.assertEqual(common_line(faces), (1, 3, 0, 0))
        faces[-1] = face(1, 4, F(1, 2**50))
        with self.assertRaisesRegex(ValueError, "common source"):
            common_line(faces)

    def test_cut_is_rational(self):
        triangle = [(0, 0, 0), (1, 3, 0), (2, 0, 0)]
        self.assertEqual(section(triangle, F(1), 1), [F(1, 3), F(5, 3)])

    def test_segment_coverage(self):
        expected = {(1, 2): (F(0), F(100), F(0), F(0))}

        def pair(a, b):
            return "".join(
                f"rebuilt repeated direction: [{x}, 0, 0] -> [{y}, 0, 0], owners [(1, 0), (2, 0)]\n"
                for x, y in ((a, b), (b, a)))

        valid = pair(0, 0.5) + pair(0.5, 1)
        verify_log(expected, valid.encode("utf-16"))
        with self.assertRaisesRegex(ValueError, "Missing direction"):
            verify_log(expected, valid.splitlines()[0].encode())
        for mid in (0.499, 0.501):
            with self.assertRaisesRegex(ValueError, "Gap or overlap"):
                verify_log(expected, (pair(0, 0.5) + pair(mid, 1)).encode())
