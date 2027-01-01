package com.hdmitodata.receiver

import android.content.Context

/** The Rust core reports errors in English; these are the ones shown to the user. */
private val core = mapOf(
    "This card has no 640x480 YUYV mode. Only cards with the MS2130 or MS2130S chip are supported." to R.string.core_no_yuyv,
    "This card is not supported. A card with the MS2130 or MS2130S chip is required." to R.string.card_unsupported,
    "The card did not report a transfer size" to R.string.core_no_payload,
    "The card sent no picture for 5 seconds" to R.string.core_no_picture,
    "The card was unplugged" to R.string.core_unplugged,
    "The file is larger than 1 GB, which is not supported" to R.string.core_too_large,
    "Invalid file information" to R.string.core_bad_info,
    "Could not save the pairing key" to R.string.core_key_save,
    "The card's EDID is damaged. Unplug the card and plug it back in." to R.string.core_edid,
    "Could not write to the card" to R.string.core_write,
)

/** Translates a core error, keeping any technical detail after ": ". */
fun coreMessage(context: Context, text: String): String {
    core[text]?.let { return context.getString(it) }
    val head = core[text.substringBefore(": ")] ?: return text
    return context.getString(head) + ": " + text.substringAfter(": ")
}

/** Network names travel to the PC in English, so they are translated only for display. */
fun networkLabel(context: Context, name: String): String = when (name) {
    "mobile data" -> context.getString(R.string.network_mobile)
    "another network" -> context.getString(R.string.network_other)
    else -> name
}
