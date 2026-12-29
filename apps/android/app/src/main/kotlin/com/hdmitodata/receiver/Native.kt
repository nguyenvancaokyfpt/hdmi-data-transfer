package com.hdmitodata.receiver

/** Rust core, see crates/receiver/src/jni_api.rs. */
object Native {
    init { System.loadLibrary("hdmi_data_receiver") }

    @Throws(java.io.IOException::class)
    @JvmStatic external fun start(fd: Int, descriptors: ByteArray, workers: Int, dir: String): Long
    @JvmStatic external fun stop(handle: Long)
    @JvmStatic external fun status(handle: Long): String
    @JvmStatic external fun save(handle: Long, fd: Int): Boolean
    @JvmStatic external fun reset(handle: Long)

    /** Name of the network Claude may use, empty = not allowed. */
    @JvmStatic external fun claudeNetwork(handle: Long, name: String)
    @JvmStatic external fun claudeConfirm(handle: Long, same: Boolean)
    @JvmStatic external fun claudeForget(handle: Long)
}
