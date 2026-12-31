import unittest

from ios.simulator import select_device


class SimulatorTest(unittest.TestCase):
    def test_newest_available_exact_match(self):
        phone = dict(name="iPhone 17", isAvailable=True, udid="old")
        devices = {
            "com.apple.CoreSimulator.SimRuntime.iOS-26-9": [phone],
            "com.apple.CoreSimulator.SimRuntime.iOS-26-10": [dict(phone, udid="new")],
            "com.apple.CoreSimulator.SimRuntime.iOS-27-0": [
                dict(phone, isAvailable=False), dict(phone, name="iPhone 17 Pro")],
        }
        self.assertEqual(select_device(devices), "new")
        self.assertIsNone(select_device({"com.apple.CoreSimulator.SimRuntime.iOS-27-0":
                                         devices["com.apple.CoreSimulator.SimRuntime.iOS-27-0"]}))
