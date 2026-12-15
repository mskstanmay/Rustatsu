@file:OptIn(InternalParsersApi::class)

package org.rustatsu.oracle

import kotlinx.coroutines.runBlocking
import okhttp3.Cookie
import okhttp3.CookieJar
import okhttp3.HttpUrl
import okhttp3.Interceptor
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import org.json.JSONArray
import org.json.JSONObject
import org.koitharu.kotatsu.parsers.InternalParsersApi
import org.koitharu.kotatsu.parsers.MangaLoaderContext
import org.koitharu.kotatsu.parsers.MangaParser
import org.koitharu.kotatsu.parsers.bitmap.Bitmap
import org.koitharu.kotatsu.parsers.config.ConfigKey
import org.koitharu.kotatsu.parsers.config.MangaSourceConfig
import org.koitharu.kotatsu.parsers.model.ContentRating
import org.koitharu.kotatsu.parsers.model.ContentType
import org.koitharu.kotatsu.parsers.model.Manga
import org.koitharu.kotatsu.parsers.model.MangaChapter
import org.koitharu.kotatsu.parsers.model.MangaListFilter
import org.koitharu.kotatsu.parsers.model.MangaPage
import org.koitharu.kotatsu.parsers.model.MangaParserSource
import org.koitharu.kotatsu.parsers.model.MangaSource
import org.koitharu.kotatsu.parsers.model.MangaTag
import org.koitharu.kotatsu.parsers.model.RATING_UNKNOWN
import org.koitharu.kotatsu.parsers.model.SortOrder
import org.koitharu.kotatsu.parsers.network.UserAgents
import org.koitharu.kotatsu.parsers.util.generateUid
import org.koitharu.kotatsu.parsers.util.toAbsoluteUrl
import org.koitharu.kotatsu.parsers.util.toRelativeUrl
import java.util.Locale
import java.util.concurrent.TimeUnit
import kotlin.system.exitProcess

/**
 * Rustatsu oracle: runs the original Kotlin parsers and prints JSON in the same shape
 * as `rustatsu --json`, so the Rust port can be diffed against upstream behavior.
 *
 * Usage mirrors the Rust CLI:
 *   list <SOURCE> [--query Q] [--order ORDER] [--offset N]
 *   details <SOURCE> <MANGA_URL>
 *   pages <SOURCE> <CHAPTER_URL>
 *   filters <SOURCE>
 */
fun main(args: Array<String>) {
    // `--json` is accepted (and ignored) so both CLIs take identical arguments.
    val argv = args.filter { it != "--json" }
    if (argv.size < 2) usage()
    val command = argv[0]
    val source = runCatching { MangaParserSource.valueOf(argv[1].uppercase()) }
        .getOrElse { fail("unknown source: ${argv[1]}") }
    val parser = OracleContext.newParserInstance(source)
    val rest = argv.drop(2)

    val output: Any = runBlocking {
        when (command) {
            "list" -> {
                val opts = options(rest)
                val order = opts["--order"]?.let { SortOrder.valueOf(it.uppercase()) } ?: defaultOrder(parser)
                val filter = MangaListFilter(query = opts["--query"])
                val offset = opts["--offset"]?.toInt() ?: 0
                JSONArray(parser.getList(offset, order, filter).map(::mangaJson))
            }

            "details" -> mangaJson(parser.getDetails(mangaStub(parser, rest.firstOrNull() ?: usage())))
            "pages" -> JSONArray(parser.getPages(chapterStub(parser, rest.firstOrNull() ?: usage())).map(::pageJson))
            "filters" -> {
                val options = parser.getFilterOptions()
                val caps = parser.filterCapabilities
                JSONObject()
                    .put("sortOrders", JSONArray(SortOrder.entries.filter { it in parser.availableSortOrders }.map { it.name }))
                    .put(
                        "capabilities", JSONObject()
                            .put("isMultipleTagsSupported", caps.isMultipleTagsSupported)
                            .put("isTagsExclusionSupported", caps.isTagsExclusionSupported)
                            .put("isSearchSupported", caps.isSearchSupported)
                            .put("isSearchWithFiltersSupported", caps.isSearchWithFiltersSupported)
                            .put("isYearSupported", caps.isYearSupported)
                            .put("isYearRangeSupported", caps.isYearRangeSupported)
                            .put("isOriginalLocaleSupported", caps.isOriginalLocaleSupported)
                            .put("isAuthorSearchSupported", caps.isAuthorSearchSupported),
                    )
                    .put(
                        "options", JSONObject()
                            .put("availableTags", JSONArray(options.availableTags.map(::tagJson)))
                            .put("availableStates", JSONArray(options.availableStates.map { it.name }))
                            .put("availableContentRating", JSONArray(options.availableContentRating.map { it.name }))
                            .put("availableContentTypes", JSONArray(options.availableContentTypes.map { it.name }))
                            .put("availableDemographics", JSONArray(options.availableDemographics.map { it.name }))
                            .put("availableLocales", JSONArray(options.availableLocales.map { it.toLanguageTag() })),
                    )
            }

            else -> usage()
        }
    }
    println(if (output is JSONArray) output.toString(2) else (output as JSONObject).toString(2))
    exitProcess(0) // OkHttp keeps non-daemon threads alive
}

private fun usage(): Nothing = fail(
    "usage: oracle (list|details|pages|filters) <SOURCE> [args]\n" +
        "  list <SOURCE> [--query Q] [--order ORDER] [--offset N]\n" +
        "  details <SOURCE> <MANGA_URL>\n  pages <SOURCE> <CHAPTER_URL>\n  filters <SOURCE>",
)

private fun fail(message: String): Nothing {
    System.err.println(message)
    exitProcess(2)
}

private fun options(args: List<String>): Map<String, String> =
    args.chunked(2).filter { it.size == 2 }.associate { (k, v) -> k to v }

/** Same rule as AbstractMangaParser.defaultSortOrder and the Rust port. */
private fun defaultOrder(parser: MangaParser): SortOrder =
    SortOrder.entries.first { it in parser.availableSortOrders }

/** Same stub as Rust's `ParserBase::manga_stub`. */
private fun mangaStub(parser: MangaParser, url: String): Manga {
    val relative = url.toRelativeUrl(parser.domain)
    return Manga(
        id = parser.generateUid(relative),
        title = "",
        altTitles = emptySet(),
        url = relative,
        publicUrl = relative.toAbsoluteUrl(parser.domain),
        rating = RATING_UNKNOWN,
        contentRating = if (parser.source.contentType == ContentType.HENTAI) ContentRating.ADULT else null,
        coverUrl = null,
        tags = emptySet(),
        state = null,
        authors = emptySet(),
        source = parser.source,
    )
}

private fun chapterStub(parser: MangaParser, url: String): MangaChapter {
    val relative = url.toRelativeUrl(parser.domain)
    return MangaChapter(
        id = parser.generateUid(relative),
        title = null,
        number = 0f,
        volume = 0,
        url = relative,
        scanlator = null,
        uploadDate = 0L,
        branch = null,
        source = parser.source,
    )
}

// ---- JSON in the Rust serde shape ----

private fun Any?.orNull(): Any = this ?: JSONObject.NULL

private fun mangaJson(m: Manga): JSONObject = JSONObject()
    .put("id", m.id)
    .put("title", m.title)
    .put("altTitles", JSONArray(m.altTitles.toList()))
    .put("url", m.url)
    .put("publicUrl", m.publicUrl)
    .put("rating", m.rating.toDouble())
    .put("contentRating", m.contentRating?.name.orNull())
    .put("coverUrl", m.coverUrl.orNull())
    .put("tags", JSONArray(m.tags.map(::tagJson)))
    .put("state", m.state?.name.orNull())
    .put("authors", JSONArray(m.authors.toList()))
    .put("largeCoverUrl", m.largeCoverUrl.orNull())
    .put("description", m.description.orNull())
    .put("chapters", m.chapters?.let { list -> JSONArray(list.map(::chapterJson)) }.orNull())
    .put("source", m.source.name)

private fun chapterJson(c: MangaChapter): JSONObject = JSONObject()
    .put("id", c.id)
    .put("title", c.title.orNull())
    .put("number", c.number.toDouble())
    .put("volume", c.volume)
    .put("url", c.url)
    .put("scanlator", c.scanlator.orNull())
    .put("uploadDate", c.uploadDate)
    .put("branch", c.branch.orNull())
    .put("source", c.source.name)

private fun pageJson(p: MangaPage): JSONObject = JSONObject()
    .put("id", p.id)
    .put("url", p.url)
    .put("preview", p.preview.orNull())
    .put("source", p.source.name)

private fun tagJson(t: MangaTag): JSONObject = JSONObject()
    .put("title", t.title)
    .put("key", t.key)
    .put("source", t.source.name)

// ---- host context: mirrors the Kotatsu app, which the Rust port follows ----

object OracleContext : MangaLoaderContext() {
    override val cookieJar: CookieJar = MemoryCookieJar()

    override val httpClient: OkHttpClient = OkHttpClient.Builder()
        .cookieJar(cookieJar)
        .addInterceptor(CommonHeadersInterceptor)
        .connectTimeout(20, TimeUnit.SECONDS)
        .readTimeout(60, TimeUnit.SECONDS)
        .writeTimeout(20, TimeUnit.SECONDS)
        .build()

    @Deprecated("Provide a base url")
    override suspend fun evaluateJs(script: String): String? = null

    override suspend fun evaluateJs(baseUrl: String, script: String): String? = null

    override fun getConfig(source: MangaSource): MangaSourceConfig = object : MangaSourceConfig {
        override fun <T> get(key: ConfigKey<T>): T = key.defaultValue
    }

    override fun getDefaultUserAgent(): String = UserAgents.FIREFOX_MOBILE

    /** Rust's `ParserContext::new` prefers English too. */
    override fun getPreferredLocales(): List<Locale> = listOf(Locale.ENGLISH)

    override fun redrawImageResponse(response: Response, redraw: (image: Bitmap) -> Bitmap): Response =
        throw UnsupportedOperationException("image redraw is not supported by the oracle")

    override fun createBitmap(width: Int, height: Int): Bitmap =
        throw UnsupportedOperationException("bitmaps are not supported by the oracle")
}

/** Port of the Kotatsu app's CommonHeadersInterceptor (the behavior Rust mirrors). */
private object CommonHeadersInterceptor : Interceptor {
    override fun intercept(chain: Interceptor.Chain): Response {
        val request = chain.request()
        val parser = (request.tag(MangaSource::class.java) as? MangaParserSource)
            ?.let { OracleContext.newParserInstance(it) }
        val headers = request.headers.newBuilder()
        parser?.getRequestHeaders()?.forEach { (name, value) ->
            if (headers[name] == null) headers[name] = value
        }
        if (headers["User-Agent"] == null) headers["User-Agent"] = OracleContext.getDefaultUserAgent()
        if (headers["Referer"] == null && parser != null) headers["Referer"] = "https://${parser.domain}/"
        val newRequest = request.newBuilder().headers(headers.build()).build()
        return parser?.intercept(ProxyChain(chain, newRequest)) ?: chain.proceed(newRequest)
    }

    private class ProxyChain(
        private val delegate: Interceptor.Chain,
        private val request: Request,
    ) : Interceptor.Chain by delegate {
        override fun request(): Request = request
    }
}

private class MemoryCookieJar : CookieJar {
    private val cookies = mutableMapOf<String, Cookie>()

    @Synchronized
    override fun saveFromResponse(url: HttpUrl, cookies: List<Cookie>) {
        cookies.forEach { this.cookies["${it.domain}|${it.path}|${it.name}"] = it }
    }

    @Synchronized
    override fun loadForRequest(url: HttpUrl): List<Cookie> {
        val now = System.currentTimeMillis()
        cookies.values.removeAll { it.expiresAt < now }
        return cookies.values.filter { it.matches(url) }
    }
}
