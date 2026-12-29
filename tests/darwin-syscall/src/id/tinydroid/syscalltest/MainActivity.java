package id.tinydroid.syscalltest;

import android.app.Activity;
import android.os.Bundle;
import android.widget.TextView;

public class MainActivity extends Activity {
    private static native int checkBuffers();

    @Override protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        System.loadLibrary("buffers");
        int result = checkBuffers();
        if (result != 42) throw new AssertionError("Unexpected syscall result: " + result);
        TextView text = new TextView(this);
        text.setText("Syscall EFAULT OK: " + result);
        setContentView(text);
    }
}
