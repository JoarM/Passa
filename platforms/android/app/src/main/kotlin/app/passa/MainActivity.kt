package app.passa

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import app.passa.ui.PassaRoot
import app.passa.ui.PassaTheme

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        val controller = (application as PassaApplication).controller
        setContent {
            PassaTheme {
                PassaRoot(controller)
            }
        }
    }
}
