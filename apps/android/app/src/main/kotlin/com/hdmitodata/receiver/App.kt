package com.hdmitodata.receiver

import android.app.Application

class App : Application() {
    lateinit var settings: Settings
        private set
    lateinit var receiver: Receiver
        private set

    override fun onCreate() {
        super.onCreate()
        settings = Settings(this)
        receiver = Receiver(this, settings)
    }
}
