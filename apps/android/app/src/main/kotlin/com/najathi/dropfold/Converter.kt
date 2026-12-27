package com.najathi.dropfold

import java.nio.ByteBuffer
import org.json.JSONObject

class Finished(val name: String, val data: ByteArray)

class ConversionError(message: String) : Exception(message)

/** The Rust converter. */
object Converter {
    init {
        System.loadLibrary("dropfold")
    }

    private external fun convert(name: String, data: ByteArray, settings: String): ByteArray?

    /** Converts one file. Slow: call it away from the main thread. */
    fun run(name: String, data: ByteArray, options: Options): List<Finished> {
        val answer = convert(name, data, options.toJson()) ?: throw OutOfMemoryError()
        val rest = ByteBuffer.wrap(answer)
        val failed = rest.get() != 0.toByte()
        fun part() = ByteArray(rest.getInt()).also { rest.get(it) }
        if (failed) throw ConversionError(part().decodeToString())
        return buildList { while (rest.hasRemaining()) add(Finished(part().decodeToString(), part())) }
    }
}

/** What the user can choose, saved under the same names as in the desktop app. */
data class Options(
    val format: String = "webp",
    val quality: Map<String, Int> = mapOf("webp" to 80, "avif" to 60, "jpeg" to 82),
    val maxDimension: Int = 0,
    val targetSizeKb: Int = 0,
    val metadata: String = "keep",
    val seoNames: Boolean = false,
) {
    fun toJson(): String {
        val images = JSONObject()
            .put("format", format)
            .put("max_dimension", maxDimension)
            .put("target_size_kb", targetSizeKb)
            .put("metadata", metadata)
            .put("seo_filenames", seoNames)
        quality.forEach { (format, value) -> images.put("${format}_quality", value) }
        return JSONObject().put("images", images).toString()
    }

    /** These options with what another device changed. */
    fun with(changes: JSONObject): Options {
        val all = JSONObject(toJson())
        val images = all.getJSONObject("images")
        changes.optJSONObject("images")?.let { new -> new.keys().forEach { images.put(it, new.get(it)) } }
        return fromJson(all.toString())
    }

    companion object {
        fun fromJson(text: String?): Options {
            val images = text?.let { JSONObject(it).optJSONObject("images") } ?: return Options()
            val default = Options()
            return Options(
                format = images.optString("format", default.format),
                quality = default.quality.mapValues { (format, value) -> images.optInt("${format}_quality", value) },
                maxDimension = images.optInt("max_dimension"),
                targetSizeKb = images.optInt("target_size_kb"),
                metadata = images.optString("metadata", default.metadata),
                seoNames = images.optBoolean("seo_filenames"),
            )
        }
    }
}
