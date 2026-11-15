package app.passa

import android.app.Application

/** Starts the controller once per process, before any screen. */
class PassaApplication : Application() {
    lateinit var controller: AppController
        private set

    override fun onCreate() {
        super.onCreate()
        controller = AppController(this)
    }
}
