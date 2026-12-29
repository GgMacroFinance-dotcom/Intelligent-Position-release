package dev.intelligent_position.ip_app

import org.junit.Assert.assertEquals
import org.junit.Test

class PushDestinationTest {
    @Test
    fun preservesNodeAndRecognisesOfflineNotices() {
        assertEquals("bj\nt1", pushDestination("bj", "t1", "node:bj:task:1"))
        assertEquals("bj\n", pushDestination("bj", "", "node:bj:approval:1"))
        assertEquals("*\n", pushDestination("", "", "node:bj:offline"))
        assertEquals("t1", pushDestination("", "t1", "task:1"))
        assertEquals("", pushDestination("", "", "task:1"))
    }
}
