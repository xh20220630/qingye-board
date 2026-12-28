#include <jni.h>
#include <stdint.h>
#include <string.h>
#include "srtp.h"

JNIEXPORT jint JNICALL JNI_OnLoad(JavaVM *vm, void *reserved) {
    return srtp_init() == srtp_err_status_ok ? JNI_VERSION_1_6 : JNI_ERR;
}

JNIEXPORT jlong JNICALL Java_cn_qingye_cast_Srtp_create(JNIEnv *env, jobject self, jbyteArray secret, jint source) {
    if ((*env)->GetArrayLength(env, secret) != 30) return 0;
    uint8_t key[30];
    (*env)->GetByteArrayRegion(env, secret, 0, 30, (jbyte *)key);
    srtp_policy_t policy = {0};
    srtp_crypto_policy_set_rtp_default(&policy.rtp);
    srtp_crypto_policy_set_rtcp_default(&policy.rtcp);
    policy.key = key;
    policy.ssrc.type = ssrc_specific;
    policy.ssrc.value = (uint32_t)source;
    srtp_t session;
    srtp_err_status_t status = srtp_create(&session, &policy);
    memset(key, 0, sizeof(key));
    return status == srtp_err_status_ok ? (jlong)(intptr_t)session : 0;
}

JNIEXPORT jint JNICALL Java_cn_qingye_cast_Srtp_protect(JNIEnv *env, jobject self, jlong handle, jbyteArray packet, jint length) {
    if (!handle || length < 12 || length > 1400 || (*env)->GetArrayLength(env, packet) < length + SRTP_MAX_TRAILER_LEN) return -1;
    jbyte *bytes = (*env)->GetByteArrayElements(env, packet, NULL);
    if (!bytes) return -1;
    int n = length;
    srtp_err_status_t status = srtp_protect((srtp_t)(intptr_t)handle, bytes, &n);
    (*env)->ReleaseByteArrayElements(env, packet, bytes, 0);
    return status == srtp_err_status_ok ? n : -1;
}

JNIEXPORT void JNICALL Java_cn_qingye_cast_Srtp_release(JNIEnv *env, jobject self, jlong handle) {
    if (handle) srtp_dealloc((srtp_t)(intptr_t)handle);
}
