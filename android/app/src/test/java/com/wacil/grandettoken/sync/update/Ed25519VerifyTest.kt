package com.wacil.grandettoken.sync.update

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** RFC 8032 §7.1 官方测试向量（含正样本与单比特篡改/不可延展负样本）。 */
class Ed25519VerifyTest {
    private fun hex(s: String): ByteArray {
        val clean = s.replace(" ", "").replace("\n", "")
        return ByteArray(clean.length / 2) { i ->
            clean.substring(i * 2, i * 2 + 2).toInt(16).toByte()
        }
    }

    @Test
    fun `accepts RFC 8032 vector 1 (empty message) and rejects tampered bits`() {
        val pk = hex("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a")
        val msg = ByteArray(0)
        val sig = hex(
            "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e06522490155" +
                "5fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b",
        )
        assertTrue(Ed25519Verify.verify(pk, msg, sig))

        val badSig = sig.copyOf().apply { this[0] = (this[0].toInt() xor 1).toByte() }
        assertFalse(Ed25519Verify.verify(pk, msg, badSig))

        val badPk = pk.copyOf().apply { this[0] = (this[0].toInt() xor 1).toByte() }
        assertFalse(Ed25519Verify.verify(badPk, msg, sig))

        assertFalse(Ed25519Verify.verify(pk, byteArrayOf(0x00), sig))
    }

    @Test
    fun `accepts RFC 8032 vector 2 (1-byte message) and vector 3 (2-byte message)`() {
        val pk2 = hex("3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c")
        val msg2 = hex("72")
        val sig2 = hex(
            "92a009a9f0d4cab8720e820b5f642540a2b27b5416503f8fb3762223ebdb69da" +
                "085ac1e43e15996e458f3613d0f11d8c387b2eaeb4302aeeb00d291612bb0c00",
        )
        assertTrue(Ed25519Verify.verify(pk2, msg2, sig2))
        assertFalse(Ed25519Verify.verify(pk2, hex("73"), sig2))

        val pk3 = hex("fc51cd8e6218a1a38da47ed00230f0580816ed13ba3303ac5deb911548908025")
        val msg3 = hex("af82")
        val sig3 = hex(
            "6291d657deec24024827e69c3abe01a30ce548a284743a445e3680d7db5ac3ac" +
                "18ff9b538d16f290ae67f760984dc6594a7c15e9716ed28dc027beceea1ec40a",
        )
        assertTrue(Ed25519Verify.verify(pk3, msg3, sig3))
        assertFalse(Ed25519Verify.verify(pk3, hex("af83"), sig3))
    }

    @Test
    fun `rejects malformed lengths and non-canonical S greater than or equal to L`() {
        val pk = hex("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a")
        val highS = ByteArray(64) { 0xFF.toByte() }
        assertFalse(Ed25519Verify.verify(pk, ByteArray(0), highS))
        assertFalse(Ed25519Verify.verify(ByteArray(31), ByteArray(0), ByteArray(64)))
        assertFalse(Ed25519Verify.verify(pk, ByteArray(0), ByteArray(63)))

        // 精确测试 S == L 与 S == L + 1（防签名延展）
        val rBase = hex("5866666666666666666666666666666666666666666666666666666666666666")
        val sEqL = hex("edd3f55c1a631258d69cf7a2def9de1400000000000000000000000000000010")
        val sGtL = hex("eed3f55c1a631258d69cf7a2def9de1400000000000000000000000000000010")
        assertFalse(Ed25519Verify.verify(pk, ByteArray(0), rBase + sEqL))
        assertFalse(Ed25519Verify.verify(pk, ByteArray(0), rBase + sGtL))
    }

    @Test
    fun `rejects identity key, all small-order keys, non-canonical encodings, and off-curve points`() {
        val baseB = hex("5866666666666666666666666666666666666666666666666666666666666666")
        val sOne = ByteArray(32).apply { this[0] = 0x01 }
        val forgedSig = baseB + sOne

        // 恒等公钥（01 00..00）配 R = [1]B, S = 1 绝不得通过任何消息的验签
        val identityPk = ByteArray(32).apply { this[0] = 0x01 }
        assertFalse(Ed25519Verify.isValidPublicKey(identityPk))
        assertFalse(Ed25519Verify.verify(identityPk, ByteArray(0), forgedSig))
        assertFalse(Ed25519Verify.verify(identityPk, "arbitrary message".toByteArray(), forgedSig))

        // 全部 8 个小阶点（1/2/4/8 阶挠子群）均必须拒绝
        val lowOrderPoints = listOf(
            "0100000000000000000000000000000000000000000000000000000000000000", // order 1 (identity)
            "ecffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f", // order 2
            "0000000000000000000000000000000000000000000000000000000000000000", // order 4
            "0000000000000000000000000000000000000000000000000000000000000080", // order 4
            "c7176a703d4dd84fba3c0b760d10670f2a2053fa2c39ccc64ec7fd7792ac037a", // order 8
            "c7176a703d4dd84fba3c0b760d10670f2a2053fa2c39ccc64ec7fd7792ac03fa", // order 8
            "26e8958fc2b227b045c3f489f2ef98f0d5dfac05d3c63339b13802886d53fc05", // order 8
            "26e8958fc2b227b045c3f489f2ef98f0d5dfac05d3c63339b13802886d53fc85", // order 8
        )
        for (ptHex in lowOrderPoints) {
            val pt = hex(ptHex)
            assertFalse("small-order pk must be rejected: $ptHex", Ed25519Verify.isValidPublicKey(pt))
            assertFalse("small-order pk must fail verify: $ptHex", Ed25519Verify.verify(pt, "msg".toByteArray(), forgedSig))
        }

        // 非规范编码：y >= p、非规范 -0、非曲线点 y = 2 均返回 false 且不抛异常
        val yEqP = hex("edffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f")
        val nonCanonicalNegZero = hex("0100000000000000000000000000000000000000000000000000000000000080")
        val offCurve = ByteArray(32).apply { this[0] = 0x02 }
        for (bad in listOf(yEqP, nonCanonicalNegZero, offCurve)) {
            assertFalse(Ed25519Verify.isValidPublicKey(bad))
            assertFalse(Ed25519Verify.verify(bad, ByteArray(0), forgedSig))
        }
    }
}
