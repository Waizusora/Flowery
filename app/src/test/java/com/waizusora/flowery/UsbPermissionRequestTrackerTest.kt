package com.waizusora.flowery

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class UsbPermissionRequestTrackerTest {
    @Test
    fun preventsDuplicatePermissionRequests() {
        val tracker = UsbPermissionRequestTracker()
        assertTrue(tracker.beginRequest("usb-1"))
        assertFalse(tracker.beginRequest("usb-1"))
    }

    @Test
    fun denialSuppressesRepeatedPromptsUntilDetach() {
        val tracker = UsbPermissionRequestTracker()
        assertTrue(tracker.beginRequest("usb-1"))
        tracker.onResult("usb-1", granted = false)
        assertTrue(tracker.isDenied("usb-1"))
        assertFalse(tracker.beginRequest("usb-1"))

        tracker.onDetached("usb-1")
        assertFalse(tracker.isDenied("usb-1"))
        assertTrue(tracker.beginRequest("usb-1"))
    }

    @Test
    fun grantClearsDenialAndRequestFailureAllowsRetry() {
        val tracker = UsbPermissionRequestTracker()
        assertTrue(tracker.beginRequest("usb-1"))
        tracker.onResult("usb-1", granted = false)
        tracker.onResult("usb-1", granted = true)
        assertFalse(tracker.isDenied("usb-1"))
        assertTrue(tracker.beginRequest("usb-1"))
        tracker.onRequestFailed("usb-1")
        assertTrue(tracker.beginRequest("usb-1"))
    }

    @Test
    fun detachClearsPendingAndDeniedState() {
        val tracker = UsbPermissionRequestTracker()
        assertTrue(tracker.beginRequest("usb-1"))
        tracker.onDetached("usb-1")
        assertTrue(tracker.beginRequest("usb-1"))
    }

    @Test
    fun rejectsBlankDeviceIdentity() {
        assertFalse(UsbPermissionRequestTracker().beginRequest(" "))
    }
}
