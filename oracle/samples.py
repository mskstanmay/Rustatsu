"""Sample pages for sample_check.py, written from the Kotlin parsers and not from the ports.

They look for trouble on purpose: absolute links, missing pictures, unknown states, relative
dates, odd white space. Sources that share an engine share its pages.
"""

import base64
import json
import math

import png

CASES = []


def case(*args, routes, known=(), fails=False):
    """`routes`: (regex on "METHOD address", page or status). `known`: regexes of differences that
    are deliberate; the comment next to them or in the port says why."""
    CASES.append({"args": list(args), "routes": routes, "known": list(known), "fails": fails})


def filters(**values):
    return json.dumps(values, ensure_ascii=False)


def tag(key, source, title="T"):
    return {"title": title, "key": key, "source": source}


def page(body, head=""):
    return f"<!DOCTYPE html><html><head><title>x</title>{head}</head><body>{body}</body></html>"


# ---------- BatCave ----------

S = "BATCAVE"
LIST = page("""
<div class="readed d-flex short"><a class="readed__img img-fit-cover anim" href="https://batcave.biz/101-one.html"><img data-src="/uploads/a.jpg" src="x.gif"></a>
 <h2 class="readed__title"><a href="/x">One &amp;  Two</a></h2></div>
<div class="readed d-flex short"><a class="readed__img img-fit-cover anim" href="/102-two.html"><img src="b.jpg"></a>
 <h2 class="readed__title"><a href="/x"> Second <b>One</b></a></h2></div>""")
DATA = {"news_id": 7, "chapters": [
    {"id": 12, "posi": 2.5, "title": "Issue #2", "date": "03.02.2024"},
    {"id": 11, "posi": 1, "title": None, "date": "bad"},
    {"id": 10, "title": "", "date": None}], "x": {"y": 1}}
DETAILS = page(f"""
<ul><li><div>Publisher:</div> DC  Comics </li><li>Release type: Ongoing</li></ul>
<div class="page__text full-text clearfix"> Some <i>text</i><br>here </div>
<a href="/genres/1/">horror</a><a href="/genres/9/">Unknown</a><a href="https://batcave.biz/genres/2">Sci-fi</a>
<script>window.__DATA__ = {json.dumps(DATA)}; window.other = {{"a":1}};</script>""")
GENRES = page('<script>window.__XFILTER__ = {"filter_items":{"g":{"title":"Genre","values":['
              '{"id":1,"value":"HORROR"},{"id":2,"value":"sci-fi"},{"id":3,"value":"slice of life"}]}}};</script>')
R = [(r"/ComicList|/search/", LIST), (r"/comix/", GENRES), (r"/101-one", DETAILS)]
# Upstream copies the address of the link as it is, even one without a domain.
LINK = [r"^\$\[1\]\.publicUrl"]
case("list", S, routes=R, known=LINK)
case("list", S, "--offset", "20", routes=R, known=LINK)
case("list", S, "--filter", filters(yearFrom=2000, yearTo=2020, tags=[tag("1", S), tag("2", S)]), routes=R, known=LINK)
case("list", S, "--query", "bat  man & co", "--offset", "20", routes=R, known=LINK)
case("filters", S, routes=R)
case("details", S, "/101-one.html", routes=R)
case("details", S, "/101-one.html", routes=[(r"/comix/", 500), *R])
case("details", S, "/101-one.html", fails=True, routes=[(r"/101-one", page("<p>nothing</p>"))])
case("details", S, "/101-one.html", routes=[(r"/101-one", page(
    '<li>Publisher:</li><li>Release type: Complete</li><script>window.__DATA__ = {"news_id":8,"chapters":[]};</script>'))])
case("pages", S, "/reader/7/12", routes=[(r"/reader/7/12", page(
    r'<script>window.__DATA__ = {"a":1,"images":["https:\/\/img.batcave.biz\/1.jpg", "\/img\/2.jpg"],"z":[1]};</script>'))])

# ---------- MangaMana ----------

S = "MANGAMANA"
SEARCH = [{"slug": "one-piece", "name": "One Piece", "otherNames": "OP", "caution": 0, "summary_old": "Text", "status_id_fr": 1},
          {"slug": "b", "name": "B", "otherNames": None, "caution": 2, "summary_old": "", "status_id_fr": 3},
          {"slug": "c", "name": "C", "summary_old": "x"}]
HOME = page("""<div class="row"><div class="col_home"><img data-src="https://cdn.manga-mana.com/a b.jpg"><h4><a href="https://www.manga-mana.com/m/one">One  <b>1</b></a></h4></div>
<div class="col_home"><img data-src="x.jpg" data-adult="https://cdn.manga-mana.com/18.jpg"><h4><a href="/m/two">Two</a></h4></div>
<div class="col_home"><img data-src="/y.jpg" data-adult=""><h4><a href="/m/three">Three</a></h4></div>
<div class="col_home"><h4><a href="/m/four">Four</a></h4></div></div>""")
TOKEN = page("""<select class="selectpicker"><option value="">Tous</option><option value="3">Action</option><option value="4">Aventure </option></select>
<select class="selectpicker"><option value="1">En cours</option></select>""", '<meta name="csrf-token" content="tok">')
CARDS = """<div class="p-2"><div class="col"><a href="https://www.manga-mana.com/m/one"><img data-src="https://cdn.x/a.jpg"></a><h2 class="fs-6">One</h2>
<div class="mangalist_item_othernames">Uno</div><div id="avgrating">4.5<span>/5</span></div><div class="mangalist_item_description">About  one</div>
<div class="mb-1"><a href="/liste-mangas?category=3">Action</a><a href="/liste-mangas?category=4">Aventure</a></div></div>
<div class="col"><a href="/m/two"><img data-src="b.jpg" data-adult="https://cdn.x/18.jpg"></a><h2 class="fs-6">Two</h2></div></div>"""
CHAPTERS = ('<ul class="list-unstyled"><li><a class="chapter_link" href="{0}/12-5"><div class="chapter"><div>Chapitre 12.5 <span>new</span></div></div><span class="small">3 févr. 2024</span></a></li>'
            '<li><a class="chapter_link" href="https://www.manga-mana.com{0}/11"><div class="chapter"><div>Chapitre 11</div></div><span class="small">15 août 2023</span></a></li>'
            '<li><a class="chapter_link" href="{0}/10"><span class="small">hier</span></a></li></ul>')
INFO = """<div class="show_details"><div class="d-flex">Statut : <span>{0}</span></div><span itemprop="author">Oda</span></div>
<dd itemprop="description">Long  text</dd><div id="avgrating">3.75</div>
<ul class="list-unstyled"><li><a class="category" href="/liste-mangas?category=3">Action</a></li></ul>"""
PAGED = page(INFO.format("En Cours") + CHAPTERS.format("/m/one") +
             '<ul class="pagination"><li><a class="page-link" href="?page=2">2</a><a class="page-link" href="/m/one?page=3">3</a></li></ul>')
R = [(r"/search-live", json.dumps(SEARCH)), (r"POST .*/liste-mangas", json.dumps({"html": CARDS})), (r"/liste-mangas", TOKEN),
     (r"/m/one\?page=2", page(CHAPTERS.format("/m/one/p2"))), (r"/m/one\?page=3", page("<p>none</p>")), (r"/m/one$", PAGED),
     (r"/m/two$", page(INFO.format("Abandonné") + CHAPTERS.format("/m/two"))), (r"/\?page=", HOME)]
case("list", S, routes=R)
case("list", S, "--offset", "25", routes=R)
case("list", S, "--query", "one piece é", routes=R)
case("list", S, "--query", "one", "--offset", "3", routes=R)
# Other names are read per title instead of taken from the first one.
FIRST_NAMES = [r"altTitles"]
for order in ("RATING", "RATING_ASC", "ALPHABETICAL", "ALPHABETICAL_DESC", "NEWEST", "NEWEST_ASC"):
    case("list", S, "--order", order, routes=R, known=FIRST_NAMES)
case("list", S, "--order", "RATING", "--filter", filters(tags=[tag("3", S)], states=["FINISHED"]), "--offset", "25", routes=R, known=FIRST_NAMES)
case("filters", S, routes=R)
case("details", S, "/m/one", routes=R)
case("details", S, "/m/two", routes=R)
case("pages", S, "/m/one/12-5", routes=[(r"/m/one/12-5", page(
    '<script>var cdn = "cdn2"; var x = 1;</script><script>var slug = "one"; var pages = [{"image":"01.webp","version":3},{"image":"02.webp","version":0}]; var next_chapter = "/m/one/13";</script>'))])

# ---------- MangaMoins ----------

S = "MANGAMOINS"
HOME = page("""<div class="sortie"><a href="?scan=OP12">x</a><a href="?scan=OP11.5">x</a><a href="?scan=OPC3">x</a><a href="?scan=LCDL4.3">x</a><a href="/other">x</a></div>""")
def scans(*names):
    return [(rf"HEAD .*/files/scans/({'|'.join(n.replace('.', '[.]') for n in names)})/thumbnail", " ")]
R = [(r"GET https://mangamoins.com/?$", HOME)]
case("list", S, routes=R)
case("filters", S, routes=R)
case("details", S, "OP", routes=R + scans("OP12", "OP11", "OP9", "OP5", "OP1"))
# Six chapters are asked for at a time, so a few more past the end of the series.
case("details", S, "OP", routes=[(r"GET https://mangamoins.com/?$", HOME.replace("OP12", "OP50")), *scans("OP50", "OP49", "OP47", "OP42")], known=[r"^\$requests"])
case("details", S, "OP", routes=R + scans("OP12", "OP11", "OP10", "OP9", "OP8", "OP7", "OP6", "OP5", "OP4", "OP3", "OP2", "OP1"))
case("details", S, "LCDL", routes=R + scans("LCDL4", "LCDL4.2", "LCDL4.3", "LCDL3", "LCDL2.2", "LCDL1.3", "LCDL1"))
case("details", S, "JKM", routes=R)
# With the port, so that neither side shortens the address of the chapter, which is a full one here.
case("pages", S, "https://mangamoins.com:443/?scan=OP12", routes=[(r"scan=OP12", page("", """
<link rel="preload" as="image" href="./files/scans/OP12/01.png"><link rel="preload" as="image" href="/files/scans/OP12/02.png"><link rel="preload" as="font" href="/a.woff">
<link rel="preload" as="image" href="https://mangamoins.com/files/scans/OP12/03.png">"""))])

# ---------- FoxTruyen ----------

S = "TRUYENGG"
LIST = page("""<div class="list_item_home"><div class="item_home"><div class="image-cover"><img data-src="/c/1.jpg"></div><a class="book_name" href="https://foxtruyen.com/truyen-tranh/mot-1.html"> Một  </a></div>
<div class="item_home"><a class="book_name" href="/truyen-tranh/hai-2.html">Hai &lt;2&gt;</a></div></div>""")
DETAILS = page("""<h2 class="other-name"> Other ; Name </h2><div><p>Tác Giả</p><p>Ai  Đó</p><p>Trạng Thái</p><p>Hoàn Thành</p></div>
<a class="clblue" href="/the-loai/hanh-dong-26.html">HÀNH động</a><a class="clblue" href="/the-loai/x-7.html">ngôn tình</a>
<div class="story-detail-info"><p>Nội  dung</p><p>hai</p></div>
<ul class="list_chap"><li class="item_chap"><a href="/truyen-tranh/mot-1-chap-2.html">Chương 2</a><span class="cl99">05/11/2023</span></li>
<li class="item_chap"><a href="https://foxtruyen.com/truyen-tranh/mot-1-chap-1.html">Chương 1</a><span class="cl99">hôm qua</span></li></ul>""")
R = [(r"/tim-kiem-nang-cao.html", page("""<div class="advsearch-form"><div class="genre-item"><span data-id="26"></span> hành động</div><div class="genre-item"><span data-id="7"></span>NGÔN tình</div></div>""")),
     (r"/tim-kiem", LIST), (r"/truyen-tranh/mot-1.html", DETAILS)]
for order in ("NEWEST", "NEWEST_ASC", "UPDATED", "UPDATED_ASC", "POPULARITY", "POPULARITY_ASC"):
    case("list", S, "--order", order, routes=R)
case("list", S, "--query", "một & hai", "--offset", "42", routes=R)
for kind in ("MANGA", "MANHWA", "MANHUA", "COMICS", "OTHER"):
    case("list", S, "--filter", filters(types=[kind], states=["ONGOING"], tags=[tag("26", S), tag("7", S)], tagsExclude=[tag("1", S), tag("2", S)]), routes=R)
case("filters", S, routes=R)
case("details", S, "/truyen-tranh/mot-1.html", routes=R)
case("details", S, "/truyen-tranh/mot-1.html", routes=[(r"mot-1", page("<p>Tác Giả</p><p></p><p>Trạng Thái</p><p>Đang Cập Nhật</p>"))])
case("pages", S, "/truyen-tranh/mot-1-chap-2.html", routes=[(r"chap-2", page("""<div class="content_detail"><img src="/i/1.jpg"><img data-src="https://cdn.x/2.jpg" src="/l.gif"><img data-original="//cdn.x/3.jpg?a=1&amp;b=2"></div>"""))])

# ---------- MyReadingManga ----------

S = "MYREADINGMANGA"
# Upstream claims to be Chrome and sends a random header to pass for a browser; the port does not.
HONEST = [r"\$requests.*(User-Agent|X-Requested-With)"]
LIST = page("""<div class="content-archive">
<article class="post"><a class="entry-image-link" href="/a"><img data-src="https://myreadingmanga.info/a.jpg?w=1" src="data:x"></a><h2 class="entry-title"><a href="https://myreadingmanga.info/one/">[Artist (Circle)] One [Eng] (Part 1) (Series)</a></h2></article>
<article class="post"><a class="entry-image-link" href="/b"><img data-lazy-src="/lazy" src="b.gif"></a><h2 class="entry-title"><a href="https://myreadingmanga.info/two/">Two</a></h2></article>
<article class="post"><a class="entry-image-link"><img src="/c.webp"></a><h2 class="entry-title"><a href="/three/">Three [x</a></h2></article>
<article class="post category-video"><h2 class="entry-title"><a href="/v/">Video</a></h2></article><article class="post"><p>no title</p></article></div>""")
BODY = """<h1 class="entry-title">[Artist] One [Eng]</h1><time class="entry-time">March 5, 2021</time>
<span class="entry-terms"><span>Genre:</span> <a href="https://myreadingmanga.info/genre/school-life/">School Life,</a> <a href="/genre/yaoi/">Yaoi</a></span>
<span class="entry-terms"><span>Status:</span> <a href="/status/{0}/">{0}</a></span>
<div class="entry-content">{1}</div><span class="entry-tags"><a href="/tag/x/">x</a><a href="/tag/y/">Name (Circle)</a></span>"""
RICH = """<p class="alt-title-class">Alt</p><p>First name</p><p> </p><p>Second</p><p class="info-class">Info</p><p>Line  one</p><p></p><p>Line two</p>
<p class="chapter-class">c</p><div class="chapter-class">Chapters</div><p>Chapter 1: Start 1</p><div class="entry-pagination"><a class="page-numbers">2</a><a class="page-numbers">3</a><a class="page-numbers">Next</a></div>"""
R = [(r"/one/$", page(BODY.format("Ongoing", RICH))), (r"/two/$", page(BODY.format("Dropped", "<p><strong>Bold</strong> x <strong>two</strong></p>").replace("Name (Circle)", "none"))),
     (r"/three/$", page("<h1 class='entry-title'>Plain</h1><time class='entry-time'>5 March</time>")),
     (r"info/?$", page("""<div><h4 class="widget-title widgettitle">Genres</h4><div class="tagcloud"><a href="https://myreadingmanga.info/genre/action/">Action (12)</a><a href="/genre/bl">BL</a></div></div>""")),
     (r"ep_sort", LIST)]
case("list", S, routes=R, known=HONEST)
case("list", S, "--order", "NEWEST", "--offset", "18", routes=R, known=HONEST)
case("list", S, "--order", "NEWEST_ASC", "--query", "one  two", "--filter", filters(tags=[tag("bl", S), tag("yaoi", S)], states=["PAUSED"], locale="fr"), routes=R, known=HONEST)
for locale in ("en", "ja", "zh", "zh-TW", "zh-HK", "de", "es", "pt", "id", "he", "fil", "no", "nl", "ms", "xx"):
    case("list", S, "--filter", filters(locale=locale, states=["ABANDONED"]), routes=R, known=HONEST)
case("filters", S, routes=R, known=HONEST)
for url in ("/one/", "/two/", "/three/"):
    case("details", S, url, routes=R, known=HONEST)
case("pages", S, "/one/2/", known=HONEST, routes=[(r"/one/2/", page("""<div class="entry-content"><img class="img-myreadingmanga" data-src="/i/1.jpg" src="data:a"><div><img src="/i/2.png?x"><img src="/i/2.png?x"></div>
<div><img src="/i/GH-ad.jpg"><img src="/i/nucarnival.jpg"><img src="/i/none"><img data-cfsrc="https://cdn.x/3.jpeg"></div><p><img src="/i/not.jpg"></p></div>"""))])
# Both drop everything uploaded since 2020 as an advertisement.
case("pages", S, "/one/", known=HONEST, routes=[(r"/one/", page("""<div class="entry-content"><div><img src="/i/1.jpg"><img src="/wp-content/uploads/2024/01/2.jpg"></div></div>"""))])

# ---------- Kuro Neko ----------

S = "KURONEKO"
LIST = page("""<div class="grid"><div class="relative"><a href="/truyen/mot"><div class="cover" style="background-image: url('https://cdn.x/1.jpg')"></div></a><div class="p-2"><a class="text-ellipsis" href="/truyen/mot">Một</a></div></div>
<div class="relative"><a href="https://vi-hentai.moe/x"></a><a href="/truyen/hai"></a><div class="p-2"><a class="text-ellipsis">Hai  <i>2</i></a></div></div></div>""")
DETAILS = page("""<div class="grow"><div>Tên khác: <span>Alt 1</span><span>Alt 2</span></div></div><div class="mt-2">Tác giả: <span><a href="/tac-gia/a">Tên A</a><a>B</a></span></div>
<div class="mt-2">Tình trạng: <span class="text-blue-500">Đã hoàn thành</span></div><div class="mt-2">Nhóm dịch: <span><a>Nhóm X</a></span></div>
<div class="mt-2">Thể loại: <a class="bg-gray-500" href="/the-loai/big/">Big</a><a class="bg-gray-500" href="https://vi-hentai.moe/the-loai/small">small</a></div>
<div class="justify-between"><ul class="overflow-y-auto overflow-x-hidden"><li><a href="/truyen/mot/chap-2"><span class="text-ellipsis">Chap 2</span></a><span class="timeago" datetime="2024-03-01 10:20:30">x</span></li>
<li><a href="https://vi-hentai.moe/truyen/mot/chap-1"></a><span class="timeago" datetime="now">x</span></li></ul></div>""", '<meta name="description" content=" Mô tả &quot;x&quot; ">')
R = [(r"/tim-kiem$", page("""<div class="grid grid-cols-3"><label @click="toggleGenre('12')"> Big </label><label @click="other()">no</label><label @click="toggleGenre('13')">Small</label></div>""")),
     (r"/tim-kiem|/tac-gia", LIST), (r"/truyen/mot$", DETAILS)]
for order in ("ALPHABETICAL", "ALPHABETICAL_DESC", "UPDATED", "NEWEST", "POPULARITY"):
    case("list", S, "--order", order, routes=R)
case("list", S, "--query", "một & hai", "--offset", "30", "--filter", filters(states=["ONGOING", "FINISHED"], tags=[tag("12", S), tag("13", S)], tagsExclude=[tag("1", S)]), routes=R)
case("list", S, "--filter", filters(author="Tên A", states=["FINISHED"]), "--order", "POPULARITY", routes=R)
case("list", S, fails=True, routes=[(r"/tim-kiem", page('<div class="grid"><div class="relative">x</div></div>'))])
case("filters", S, routes=R)
case("details", S, "/truyen/mot", routes=R)
case("details", S, "/truyen/mot", routes=[(r"/truyen/mot", page('<div class="mt-2">Tình trạng: <span class="text-blue-500">Đang tiến hành</span></div>'))])
case("pages", S, "/truyen/mot/chap-2", routes=[(r"chap-2", page("""<div class="text-center"><img src="/i/1.jpg"><img data-src="https://cdn.x/2.jpg"></div>"""))])

# ---------- MimiHentai ----------

S = "MIMIHENTAI"
# Upstream calls itself "Kotatsu".
OWN_NAME = [r"\$requests.*User-Agent"]
ITEMS = [{"id": 5, "title": "Một", "description": "D", "differentNames": ["A", "", "B", "A"], "authors": [{"name": "X"}, {"name": "Y"}],
          "genres": [{"id": 1, "name": "big"}], "coverUrl": "https://cdn.x/5.jpg"},
         {"id": 9007199254740993, "title": "", "description": None, "authors": [], "genres": [], "coverUrl": "https://cdn.x/6.jpg"}]
INFO = {"id": 5, "title": "Một", "description": None, "uploader": {"displayName": "Up"}, "genres": [{"id": 1, "name": "big thing"}, {"id": 2, "name": "ĐAM MỸ"}]}
GALLERY = [{"id": 71, "title": "Chap 2", "order": 2.5, "createdAt": "2024-05-06T07:08:09.123456"}, {"id": 70, "title": None, "createdAt": "2024-05-01T00:00:00.000001"}]
R = [(r"/top-manga", json.dumps([{k: v for k, v in i.items() if k not in ("authors", "genres") or v} for i in ITEMS])), (r"/genres", json.dumps(INFO["genres"])),
     (r"/tatcatruyen|/advance-search", json.dumps({"data": ITEMS})), (r"/info/5", json.dumps(INFO)), (r"/gallery/5", json.dumps(GALLERY))]
for order in ("UPDATED", "ALPHABETICAL", "POPULARITY", "POPULARITY_TODAY", "POPULARITY_WEEK", "POPULARITY_MONTH", "RATING"):
    case("list", S, "--order", order, routes=R, known=OWN_NAME)
    case("list", S, "--order", order, "--offset", "18", "--filter", filters(author="X Y", tags=[tag("1", S), tag("2", S)], tagsExclude=[tag("3", S), tag("4", S)]), routes=R, known=OWN_NAME)
case("list", S, "--query", "một & hai", routes=R, known=OWN_NAME)
case("list", S, "--filter", filters(tagsExclude=[tag("3", S), tag("4", S)]), "--offset", "18", routes=R, known=OWN_NAME)
case("filters", S, routes=R, known=OWN_NAME)
case("details", S, "/api/v2/manga/info/5", routes=R, known=OWN_NAME)
case("pages", S, "/api/v2/manga/chapter?id=71", known=OWN_NAME, routes=[(r"chapter\?id=71", json.dumps({"pages": [
    {"imageUrl": "https://cdn.x/1.jpg", "drm": "0a0b00"}, {"imageUrl": "https://cdn.x/2.jpg", "drm": None}, {"imageUrl": "https://cdn.x/3.jpg"}]}))])

# ---------- KomikzoId ----------

S = "KOMIKZOID"
LIST = page("""<div class="col-6"><div class="product__item"><a href="https://komikzoid.id/manga/satu"><div class="product__item__pic" data-setbg="/c/1.jpg"></div></a><div class="product__item__text"><ul><li>Manga</li></ul><h5>Satu &amp; Dua</h5></div></div></div>
<div class="col-6"><div class="product__item"><a href="/manga/dua"></a><div class="product__item__pic"></div><div class="product__item__text">Dua</div></div></div>""")
DETAILS = """<div class="anime__details__text"><p>Isi <b>tebal</b> &amp; x</p><p>dua</p></div><div class="anime__details__widget"><ul><li>Status: {0}</li>
<li>Categorie: <a href="/manga?categorie=action">action,</a> <a href="/manga?categorie=slice-of-life">slice of life</a></li></ul></div>
<div class="anime__details__episodes"><a href="https://komikzoid.id/manga/satu/2">Ch 2</a><a href="/manga/satu/1"> Ch  1 </a></div>"""
R = [(r"/manga\?page", LIST), (r"/manga$", page("""<div class="product__page__filter"><div>Genre: <select><option value="">all</option><option value="action">ACTION</option><option value="slice">slice of LIFE</option></select></div><div>Sort: <select><option value="z">zz</option></select></div></div>""")),
     (r"/manga/satu$", page(DETAILS.format("Ongoing"))), (r"/manga/dua$", page(DETAILS.format("Tamat")))]
for order in ("UPDATED", "POPULARITY", "ALPHABETICAL", "NEWEST"):
    case("list", S, "--order", order, routes=R)
case("list", S, "--query", "satu dua", "--offset", "24", "--filter", filters(tags=[tag("action", S)]), routes=R)
for kind in ("MANGA", "MANHWA", "MANHUA"):
    case("list", S, "--filter", filters(types=[kind]), routes=R)
case("filters", S, routes=R)
case("details", S, "/manga/satu", routes=R)
case("details", S, "/manga/dua", routes=R)
case("pages", S, "/manga/satu/2", routes=[(r"/satu/2", page("""<div class="read-img"><img onerror="this.onerror=null;this.src=`https://cdn.x/1.jpg`;" src="/broken"><img onerror="this.onerror=null;this.src=`/i/2.jpg`;"></div>"""))])
case("pages", S, "/manga/satu/1", routes=[(r"/satu/1", page(r"""<script>var a = 1; var pages = [{"page_image":"https:\/\/cdn.x\/1.jpg","n":1},{"page_image":"/i/2.jpg"}]; var b = 2;</script>"""))])

# ---------- HotComics ----------

S = "HOTCOMICS"
HONEST = [r"\$requests.*User-Agent"]
LIST = page("""<ul><li itemtype="https://schema.org/ComicSeries"><a href="/en/one/1.html"><img data-src="https://cdn.x/1.jpg"><span class="ico-18plus"></span></a><p class="title">One</p><p class="writer">W, X</p><p class="etc"><span>Drama</span><span>Nope</span></p><p itemprop="description">D  d</p>FIN</li>
<li itemtype="https://schema.org/ComicSeries"><a href="https://hotcomics.me/en/two/2.html"></a><p class="title">Two</p></li><li itemtype="https://schema.org/ComicSeries" class="no-comic"><a href="/x">x</a></li></ul>""")
EPISODES = page("""<div class="title_content_box"><h2>About  it</h2></div><ul id="tab-chapter"><li><a onclick="popupLogin('https://hotcomics.me/en/one/1/ep-1.html', 1)"><span class="num">1</span><span class="cell-num">Episode 1</span><span class="cell-time">Jan 02, 2024</span></a></li>
<li><a onclick="popupLogin('/en/one/1/ep-2.html')"><span class="cell-num">Episode 2</span><span class="cell-time">soon</span></a></li><li><a onclick="x()"><span class="num">3.5</span></a></li></ul>""")
GENRES = page("""<ul class="genres-list"><li class="on"><a href="/en/genres">All</a></li><li><a href="/en/genres/Drama">Drama</a></li><li><a href="/en/genres/BL">BL</a></li><li><a href="/en/genres/">Empty</a></li></ul>""")
R = [(r"/genres$", GENRES), (r"/genres|/search", LIST), (r"/one/1.html", EPISODES)]
case("list", S, routes=R, known=HONEST)
case("list", S, "--offset", "24", "--filter", filters(tags=[tag("Drama", S)]), routes=R, known=HONEST)
case("list", S, "--query", "one & two", "--offset", "24", routes=R, known=HONEST)
# Upstream marks every title as finished when one of them is.
case("list", S, routes=[R[0], (r"/genres", LIST.replace("FIN", '<i class="ico_fin"></i>'))], known=[*HONEST, r"\$\[1\]\.state"])
case("filters", S, routes=R, known=HONEST)
case("details", S, "/one/1.html", routes=R, known=HONEST)
case("details", S, "/one/1.html", routes=[(r"/one", page("<p></p>"))], known=HONEST)
case("pages", S, "https://hotcomics.me/en/one/1/ep-1.html", known=HONEST, routes=[(r"ep-1", page("""<div id="viewer-img"><img src="/i/1.jpg"><img data-src="https://cdn.x/2.jpg?a=1" src="/l.gif"></div>"""))])

# ---------- WpComics ----------

WP = {"NETTRUYEN": "nettruyenar.com", "NETTRUYENVIE": "nettruyenvia.com", "NHATTRUYENVN": "nhattruyenqq.com", "NETTRUYENHE": "nettruyenhe.com"}
WP_LIST = """<div class="items"><div class="item"><div class="image"><a href="https://{0}/truyen-tranh/mot-12"><img src="https://cdn.x/s.jpg" data-original="https://cdn.x/1.jpg"></a></div><h3><a href="/x">H3</a></h3>
<div class="box_tootip"><div class="title">Một</div><div class="message_main"><p><label>Tình trạng:</label>Đang tiến hành</p><p><label>Thể loại:</label>Action, Drama , Lạ</p><p><label>Tác giả:</label>Ai  Đó</p></div><div class="box_text">Mô  tả</div></div></div>
<div class="item"><div class="image"><a href="/truyen-tranh/hai-13"><img src="/rel.jpg"></a></div><h3><a>Hai</a></h3></div>
<div class="item"><div class="image"><a href="//other.x/ba-14"><img src="https://cdn.x/3.jpg" alt="x"></a></div><h3><a>Ba</a></h3><div class="box_tootip"><div class="message_main"><p>Tình trạng: <b>x</b>Hoàn thành</p><p>Tác giả:<label></label></p></div></div></div>
<div class="item"><h3><a>No link</a></h3></div></div>"""
WP_INFO = """<h2 class="other-name"> Other </h2><div class="col-info"><ul><li class="author"><p class="name">Tác giả</p><p class="col-xs-8">A - B</p></li><li class="status"><p class="name">x</p><p class="col-xs-8">{1}</p></li>
<li class="kind"><p class="name">Thể loại</p><p class="col-xs-8"><a>Action</a> - <a>Drama</a> - <a>Lạ</a></p></li></ul></div><div class="star"><input value="{2}"></div>
<div class="detail-content"><h3>x</h3><p>Nội dung <b>đậm</b> &amp; x</p><p>hai</p><div>Trong <i>div</i></div></div>
<div class="list-chapter"><ul><li class="row heading">x</li><li class="row"><a href="https://{0}/truyen-tranh/mot/chap-9/9">Chapter 9</a><div class="col-xs-4">3 ngày trước</div></li>
<li class="row"><a href="/truyen-tranh/mot/chap-8/8">Chapter 8</a><div class="col-xs-4">10:30 05/11</div></li><li class="row"><a href="/truyen-tranh/mot/chap-7/7">Chapter 7</a><div class="col-xs-4">05/11/23</div></li>
<li class="row"><a href="/truyen-tranh/mot/chap-6/6">Chapter 6</a><div class="col-xs-4">20 phút trước</div></li><li class="row"><a href="/truyen-tranh/mot/chap-5/5">Chapter 5</a><div class="col-xs-4">5 giờ trước</div></li>
<li class="row"><a href="/truyen-tranh/mot/chap-4/4">Chapter 4</a><div class="col-xs-4">1 năm trước</div></li><li class="row"><a href="/truyen-tranh/mot/chap-3/3">Chapter 3</a></li>
<li class="row"><a href="/truyen-tranh/mot/chap-2/2">Chapter 2</a><div class="col-xs-4">2 tháng trước</div></li></ul></div>"""
WP_CHAPTERS = {"data": [{"chapter_id": "92", "chapter_slug": "chuong-2", "chapter_name": "Chapter 2", "chapter_num": "2.5", "updated_at": "2024-02-03 04:05:06"},
                        {"chapter_id": "91", "chapter_slug": "chuong-1", "chapter_name": None, "chapter_num": "x", "updated_at": "never"}]}
for S, domain in WP.items():
    if S == "NETTRUYENHE":
        genres = '<div class="genre-item"><span data-id="1"></span> Action</div><div class="genre-item"><span data-id="2"></span>Drama</div><div class="genre-item"><span data-id=""></span>None</div>'
        listed = r"/tim-kiem-nang-cao/|/search/"
    else:
        genres = '<div class="dropdown-genres"><select><option value="https://x/tim-truyen">Tất cả</option><option value="https://x/tim-truyen/action">Action</option><option value="/tim-truyen/drama">Drama</option><option value="/tim-truyen/">Empty</option></select></div>'
        listed = r"/tim-truyen(/\w+)?\?"
    R = [(listed, page(WP_LIST.format(domain))), (r"/tim-", page(genres)), (r"ChapterList", json.dumps(WP_CHAPTERS)),
         (r"/truyen-tranh/mot-12$", page(WP_INFO.format(domain, "Đang tiến hành", "4.5"))), (r"/truyen-tranh/hai-13$", page(WP_INFO.format(domain, "Hoàn thành", "x"))),
         (r"/truyen-tranh/trong-1$", page("<p>x</p>"))]
    for order in ("UPDATED", "NEWEST", "POPULARITY", "RATING", *(("ALPHABETICAL", "ALPHABETICAL_DESC") if S == "NETTRUYENHE" else ())):
        case("list", S, "--order", order, routes=R)
    case("list", S, "--query", "một & hai", "--offset", "72", routes=R)
    case("list", S, "--query", "none", routes=R[1:])
    for state in ("ONGOING", "FINISHED", *(("PAUSED", "ABANDONED") if S == "NETTRUYENHE" else ())):
        case("list", S, "--filter", filters(states=[state], tags=[tag("action", S)]), routes=R)
    case("filters", S, routes=R)
    # Upstream finds the "h" of "tháng" and counts months as hours.
    case("details", S, "/truyen-tranh/mot-12", routes=R, known=[r"chapters\[0\]\.uploadDate"] if S == "NETTRUYENHE" else [])
    case("details", S, "/truyen-tranh/hai-13", routes=R, known=[r"chapters\[0\]\.uploadDate"] if S == "NETTRUYENHE" else [])
    case("details", S, "/truyen-tranh/trong-1", routes=R)
    case("pages", S, "/truyen-tranh/mot/chuong-1", routes=[(r"chuong-1", page(f"""<div class="page-chapter"><img src="//cdn.x/1.jpg" data-original="https://{domain}/i/1.jpg"><p><img src="/no.jpg"></p></div><div class="page-chapter"><img src="/i/2.jpg"></div>
<ul><li class="blocks-gallery-item"><figure><img data-src="https://cdn.x/3.jpg"></figure></li></ul>"""))])
S = "NETTRUYENHE"
case("list", S, "--offset", "20", "--filter", filters(tags=[tag("1", S), tag("2", S)], tagsExclude=[tag("3", S), tag("4", S)]), routes=R)

# ---------- Madara ----------

MADARA = {"ERO18X": "ero18x.com", "MANHWARAW": "manhwa-raw.com", "MANHWA_ES": "manhwa-es.com", "MANHWALATINO": "manhwa-latino.com", "TOONFR": "toonfr.com", "HENTAICUBE": "hentaicube.xyz"}
MD_LIST = """<div class="row c-tabs-item__content"><a href="https://{0}/manga/one/"><img data-src="https://{0}/c/1.jpg"></a><div class="tab-summary"><h3> One  </h3><div class="mg_author"><a>Au</a></div><div class="mg_genres"><a href="https://{0}/g/action/">action</a><a href="/g/x/"></a></div>
<div class="mg_status"><div class="summary-heading">Status</div><div class="summary-content"> OnGoing </div></div></div><span class="total_votes">4.2</span></div>
<div class="row c-tabs-item__content"><a href="/manga/two/">x</a><div class="tab-summary"><h4>Two</h4><div class="mg_status"><div class="summary-content">Canceled</div></div></div></div>"""
MD_ARCHIVE = """<div class="page-item-detail"><a href="/manga/three/"><img src="/c/3.jpg"></a><div class="item-summary"><h3>Three</h3></div></div><div class="page-item-detail"><a href="/manga/four/"></a><div class="post-title">Four</div></div>"""
MD_ROW = '<li class="wp-manga-chapter"><a href="{0}">{1}</a><span class="chapter-release-date">{2}</span></li>'
NEW = {"MANHWA_ES": "¡Recién publicado!", "MANHWALATINO": "¡Recién publicado!"}


def rows(source, path):
    dates = {"MANHWA_ES": ["hace 2 días", "3 horas", "05/11", "x"], "MANHWALATINO": ["hace 2 días", "3 horas", "05/11", "x"],
             "TOONFR": ["fév 3", "août 12", "déc 25", "il y a 2 jours", "jan 1", "mar 5", "juil 14", "sep 9"], "HENTAICUBE": ["03/02/2024", "2 giờ trước", "5 phút trước", "3 ngày trước"]}.get(source, ["2 days ago", "3 hours ago", "05/11", "yesterday", "1 month ago"])
    label = {"MANHWA_ES": '</a><div class="mini-letters"><a href="#">Capítulo {0}</a></div><a>', "MANHWALATINO": "Capitulo {0}", "ERO18X": "<p>Ch  {0}</p>junk", "MANHWARAW": "<h4>Ch {0}</h4>junk"}.get(source, " Chap {0} <i>junk</i>")
    out = "".join(MD_ROW.format(f"{'https://' + MADARA[source] if i % 2 else ''}{path}ch-{i}/", label.format(i), f"<i>{d}</i>") for i, d in enumerate(dates))
    out += MD_ROW.format(f"{path}ch-new/", label.format("new"), f'<a href="#" class="c-new-tag" title="{NEW.get(source, "Newly Published!")}"><img></a>')
    return out + MD_ROW.format(f"{path}ch-old/", label.format("old"), '<a class="c-new-tag" title="5 mins ago"></a><i>01/02</i>')


MD_INFO = """<div class="post-title"><h1><span>HOT</span> One</h1></div><div class="post-content_item"><div class="summary-heading"><h5>Alternative</h5></div><div class="summary-content"> Uno ; Un </div></div>
<div class="post-content_item"><div class="summary-heading"><h5>{1}</h5></div><div class="summary-content">{2}</div></div><div class="genres-content"><a href="https://{0}/genre/action/">action (3)</a><a href="/genre/slice-of-life">Slice of life</a><a href="/genre/none">none</a></div>
<div class="description-summary"><div class="summary__content"><p>About &amp; <b>x</b></p></div></div>"""
STATUS = {"MANHWA_ES": ("Estado", "En emision"), "MANHWALATINO": ("Estado", "Finalizado"), "TOONFR": ("Statut", "En cours"), "HENTAICUBE": ("Tình trạng", "Đã hoàn thành")}
for S, domain in MADARA.items():
    head = f'<meta property="og:url" content="https://{domain}/manga/one-moved/">'
    info = MD_INFO.format(domain, *STATUS.get(S, ("Status", "On Hold")))
    chapters = f'<div class="content-area"><div class="listing-chapters_wrap"><ul>{rows(S, "/manga/one/")}</ul></div></div>'
    prefix = "webtoon-genre/" if S == "TOONFR" else "manga-genre/"
    genres = page(f"""<header><ul class="second-menu"><li><a href="https://{domain}/{prefix}action/">action</a></li><li><a href="/{prefix}bl"><i class="menu-image-title">bl stuff</i></a></li><li><a href="/other/">Other</a></li></ul></header>
<div class="genres_wrap"><ul class="list-unstyled"><li><a href="https://{domain}/{prefix}action/">Action again</a></li><li><a href="/{prefix}drama/">drama <span>(3)</span></a></li><li>x</li></ul></div>""")
    R = [(r"POST .*admin-ajax", page(MD_LIST.format(domain))), (r"/the-loai-genres", page(f'<ul class="list-unstyled"><li><a href="https://{domain}/theloai/action/">Action (3)</a></li><li><a href="/theloai/slice/">Slice of Life  (12)</a></li></ul>')),
         (r"POST .*/ajax/chapters/", rows(S, "/manga/one/")), (r"GET .*/(manga|webtoon)/$", genres), (r"/manga/one/$", page(info + chapters, head)),
         (r"/manga/two/$", page(info + '<div id="manga-chapters-holder" data-id="77"></div><div class="adult-confirm"></div>'))]
    lists = R if S != "HENTAICUBE" else [(r"[?&](s|m_orderby)=", page(MD_LIST.format(domain))), *R]
    for order in ("UPDATED", "UPDATED_ASC", "POPULARITY", "POPULARITY_ASC", "NEWEST", "NEWEST_ASC", "ALPHABETICAL", "ALPHABETICAL_DESC", "RATING", "RATING_ASC", "RELEVANCE"):
        case("list", S, "--order", order, routes=lists)
        if S == "HENTAICUBE":
            case("list", S, "--order", order, "--filter", filters(author="Ai Đó"), routes=lists)
    case("list", S, "--query", "one & two", "--offset", "24", routes=lists)
    case("list", S, routes=[(r"POST|m_orderby", page(MD_ARCHIVE))])
    case("list", S, routes=[(r"POST|m_orderby", page("<p>Not found</p>"))])
    case("list", S, "--filter", filters(tags=[tag("action", S), tag("bl", S)], tagsExclude=[tag("drama", S)], states=["PAUSED"], contentRating=["ADULT"], year=2020), routes=lists)
    case("list", S, "--filter", filters(states=["UPCOMING", "ABANDONED"], contentRating=["SAFE"]), routes=lists)
    case("filters", S, routes=R)
    case("details", S, "/manga/one/", routes=R, known=[r"chapters\[\d+\]\.number"] if S == "MANHWALATINO" else [])
    # These sites load their chapters separately when the title page has none. Upstream forgets the
    # subclass's names and "new" label then, and ManhwaLatino counts every page from its newest chapter.
    separate = {"ERO18X": [r"chapters\[1\]\.uploadDate"], "MANHWALATINO": [r"chapters\[1\]\.uploadDate"],
                "MANHWARAW": [r"chapters\[1\]\.uploadDate", r"chapters\[\d\]\.title"], "MANHWA_ES": [r"chapters\[1\]\.uploadDate", r"chapters\[\d\]\.title"]}
    if S == "HENTAICUBE":  # Its chapters come from the address the others use for lists.
        case("details", S, "/manga/two/", routes=[(r"POST .*admin-ajax", rows(S, "/manga/two/")), *R])
        # Upstream asks for a missing genre list again for every genre of the title.
        case("details", S, "/manga/two/", routes=[(r"POST .*admin-ajax", rows(S, "/manga/two/")), (r"/the-loai", 500), *R], known=[r"^\$requests"])
    else:
        case("details", S, "/manga/two/", routes=R, known=separate.get(S, ()))
    case("pages", S, "/manga/one/ch-1/?style=list", routes=[(r"/ch-1/", page(f"""<div class="main-col-inner"><div class="reading-content"><div class="page-break"><img class="wp-manga-chapter-img" data-src=" https://{domain}/i/1.jpg "></div>
<div class="page-break"><img class="wp-manga-chapter-img" src="https://cdn.x/2.jpg"></div><p><img src="/i/extra.jpg"></p></div></div>"""))])
    case("pages", S, "/manga/one/ch-1/", fails=True, routes=[(r"/ch-1/", page('<div class="content-blocked">Log in</div>'))])
S = "MANHWALATINO"
for last in (2, 3, 5):
    links = "".join(f'<span class="page"><a href="/manga/one/?t={n}">{n}</a></span>' for n in range(2, last + 1))
    more = [(rf"/manga/one/+\?t={n}$", page(f'<div class="content-area"><ul>{MD_ROW.format(f"/manga/one/x-{n}/", f"Capitulo {n}", "<i>05/11</i>")}</ul></div>')) for n in range(2, 6)]
    # Upstream asks for "/manga/one//?t=2".
    case("details", S, "/manga/one/", known=[r"chapters\[\d+\]\.number", r"^\$requests\[\d\]\.request.*one//\?t="], routes=[*more, (r"/manga/one/$", page(
        f'<div class="content-area"><div class="listing-chapters_wrap">{rows(S, "/manga/one/")}</div></div><div class="pagination">{links}</div>'))])

# ---------- ShiroDoujin ----------

S = "SHIRO_DOUJIN"
LIST = page("""<div class="flexbox2-item"><a href="https://shirodoujin.com/series/satu/"><img data-src="https://cdn.x/1.jpg"></a><div class="flexbox2-title"><span class="studio">St</span><span>Satu  1</span></div>
<div class="info"><div class="score"><i>s</i> 7.5</div></div><div class="genres"><a class="action" href="#">big ACTION</a></div></div>
<div class="flexbox2-item"><a href="/series/dua/"></a><div class="flexbox2-title"><span>Dua</span></div><div class="info"><div class="score">N/A</div></div><div class="genres"><a class="drama">drama</a></div></div>""")
DETAILS = """<div class="series-synops"><p>Isi <b>x</b></p></div><span class="status">{0}</span><div class="series-infolist"><ul><li><b>Alternative</b> <span> Alt </span></li><li><b>Author</b><span>Orang</span></li></ul></div>
<div class="series-genres"><a href="https://shirodoujin.com/genre/big-action/">big action,</a><a href="/genre/x">X y</a></div>{1}
<ul class="series-chapterlist"><li><a href="https://shirodoujin.com/satu-3/"><div class="flexch-infoz"><span>Chapter 3 <span class="date">2 days ago</span></span></div></a></li><li><a href="/satu-2/"><div class="flexch-infoz"><span>Chapter 2<span class="date">Maret 3, 2024</span></span></div></a></li>
<li><a href="/satu-1/"><div class="flexch-infoz"><span>Chapter 1<span class="date">3 h</span></span></div></a></li><li><a href="/satu-0/"><div class="flexch-infoz"><span>Chapter 0<span class="date">5 mins ago</span></span></div></a></li></ul>"""
R = [(r"/advanced-search/$", page("""<table><tr class="gnrx"><td><div class="custom-control"><input value="big-action"><label>Big action</label></div><div class="custom-control"><input value="x"><label> X </label></div></td></tr></table>""")),
     (r"/advanced-search/", LIST), (r"/series/satu/", page(DETAILS.format("Ongoing", '<div id="adt-warning"></div>'))), (r"/series/dua/", page(DETAILS.format("Completed", "")))]
# Upstream gives every title the tags of the whole page.
OWN_TAGS = [r"\.tags"]
for order in ("UPDATED", "POPULARITY", "RATING", "NEWEST", "ALPHABETICAL", "ALPHABETICAL_DESC"):
    case("list", S, "--order", order, routes=R, known=OWN_TAGS)
case("list", S, "--query", "satu & dua", "--offset", "16", "--filter", filters(year=2020, tags=[tag("big-action", S), tag("x", S)], states=["ONGOING"], types=["DOUJINSHI"]), routes=R, known=OWN_TAGS)
for kind in ("MANGA", "MANHWA", "MANHUA", "ONE_SHOT"):
    case("list", S, "--filter", filters(types=[kind], states=["FINISHED"]), routes=R, known=OWN_TAGS)
case("filters", S, routes=R)
case("details", S, "/series/satu/", routes=R)
case("details", S, "/series/dua/", routes=R)
case("pages", S, "/satu-3/", routes=[(r"/satu-3/", page("""<div class="reader-area"><p><img data-src="https://shirodoujin.com/i/1.jpg" src="/l.gif"></p><img src="https://cdn.x/2.jpg"></div>"""))])

# ---------- Shuffled page images ----------

PICTURE = png.write(70, 80, lambda x, y: (40 + x * 2, 30 + y * 2, 200 - x - y))


def scramble(key, text):
    return bytes(b ^ key[i % len(key)] for i, b in enumerate(text.encode()))


def tiles(order, number, factor):
    return scramble(str(math.pi * factor).encode(), order).hex() + f"{number:02}"


S = "MIMIHENTAI"
R = [(r"/1.jpg", PICTURE)]
SWAPPED = "|".join(f"{a}@{x},{y},{w},{h}>{b}" for a, b, (x, y, w, h) in (
    ("00", "22", (0, 0, 20, 24)), ("01", "11", (20, 0, 20, 24)), ("02", "00", (40, 0, 20, 24)), ("10", "01", (0, 24, 20, 24)), ("11", "02", (20, 24, 20, 24)),
    ("12", "20", (40, 24, 20, 24)), ("20", "10", (0, 48, 20, 24)), ("21", "12", (20, 48, 20, 24)), ("22", "21", (40, 48, 20, 24))))
for number, factor in ((0, 1.23872913102938), (17, 5.847291847392847), (40, 8.213901280149210), (44, 10.32131031284698), (45, 1.130712039820147), (77, 1.2309829040349309)):
    case("image", S, f"https://cdn.x/1.jpg#gt={tiles('sw:60|sh:72|' + SWAPPED, number, factor)}", "OUT", routes=R, known=OWN_NAME)
case("image", S, "https://cdn.x/1.jpg", "OUT", routes=R, known=OWN_NAME)

S = "CUUTRUYEN"
STRIPS = base64.b64encode(scramble(b"3141592653589793", "#v4|50-30|0-17|40-10|17-23")).decode()
case("image", S, f"https://cdn.x/1.jpg#drm_data={STRIPS}", "OUT", routes=R, known=OWN_NAME)
case("image", S, "https://cdn.x/1.jpg", "OUT", routes=R, known=OWN_NAME)
