package id.tinydroid.dexthrow;
import android.app.Activity;
import android.os.Bundle;
import android.widget.TextView;

public final class MainActivity extends Activity {
    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        TextView result = new TextView(this);
        result.setText("Result: " + invoke());
        result.setTextSize(32);
        setContentView(result);
    }

    private static int invoke() {
        try { return (Integer) Class.forName("Main").getMethod("main").invoke(null); }
        catch (ReflectiveOperationException e) { throw new AssertionError(e); }
    }
}
