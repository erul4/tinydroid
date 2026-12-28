package id.tinydroid.hellojni;

import android.app.Activity;
import android.os.Bundle;
import android.widget.TextView;

public class MainActivity extends Activity {
    private static native int answer(int value);

    @Override protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        System.loadLibrary("hello");
        int result = answer(6);
        if (result != 42) throw new AssertionError("Unexpected JNI result: " + result);
        TextView text = new TextView(this);
        text.setTextSize(32);
        text.setPadding(24, 24, 24, 24);
        text.setText("JNI OK: " + result);
        setContentView(text);
    }
}
