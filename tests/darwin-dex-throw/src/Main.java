// Raw DEX fixture: exercise exceptional exits and continue in the caller.
public final class Main {
    private static int divide(int d) { return 84 / d; }
    private static int length(int[] a) { return a.length; }
    private static int element(int[] a, int i) { return a[i]; }
    private static int cast(Object o) { return ((String) o).length(); }

    public static int main() {
        int caught = 0;
        final int[] a = {42};
        for (int i = 0; i < 128; i++) {
            try { if (divide(i & 1) != 84) return -1; }
            catch (ArithmeticException e) { caught++; }
            try { if (length((i & 1) == 0 ? null : a) != 1) return -2; }
            catch (NullPointerException e) { caught++; }
            try { if (element(a, i & 1) != 42) return -3; }
            catch (ArrayIndexOutOfBoundsException e) { caught++; }
            try { if (cast((i & 1) == 0 ? a : "42") != 2) return -4; }
            catch (ClassCastException e) { caught++; }
        }
        return caught == 256 && divide(2) == 42 ? 42 : -5;
    }
}
