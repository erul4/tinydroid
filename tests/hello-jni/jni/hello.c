// This static JNI method does not need the JNI environment or class.
int Java_id_tinydroid_hellojni_MainActivity_answer(void *env, void *cls, int value) {
    return value * 7;
}
