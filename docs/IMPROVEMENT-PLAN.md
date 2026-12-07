# خطة التحسين الشاملة والجاهزية المنتجية — Restaurant OS

> **آخر تحديث:** 2026-12-07 · **إصدار الوثيقة:** 1.3 · **الحالة:** **كل القرارات المنتجية معتمدة** — P1+P2+P7–P9 في 2026-12-06، ثم **Sprint 0 كاملاً (P3–P6 + P10–P14) في 2026-12-07** (مسجَّلة في DECISIONS.md) — المسار 1 مفتوح وبدأت C2. M1 مكتمل (§8.1) · **أول Setup.exe غير موقّع أخضر في CI** (§8.3، تشغيل 47838360804).
>
> **الهدف:** تحويل Restaurant OS من "مشروع مطوّر ممتاز" إلى **منتج داخلي يثبّته غير التقني بنقرتين**
> ويديره بلا طرفية، دون المساس بسلامة البيانات أو خط الأساس المعتمد (SPECIFICATION.md) أو القرار D1
> (نظام داخلي غير تجاري — لا multi-tenant، لا تراخيص، لا فوترة).
>
> **المرجعيات:** docs/SPECIFICATION.md · docs/ARCHITECTURE.md · docs/DECISIONS.md · docs/REMAINING-WORK.md ·
> docs/OPERATIONS.md · docs/RELEASE.md · docs/adr/

---

## فهرس الوثيقة

| § | القسم |
|---|---|
| 0 | ملخص تنفيذي وهدف قابل للقياس |
| 1 | التشخيص الحالي بأدلة من المستودع |
| 2 | المبادئ الحاكمة والقرارات المطلوبة من المالك (P1–P6) |
| 3 | قرارات التقنيات: يُبقى / يُحدَّث / يُضاف / يُمنع |
| 4 | إعادة الهيكلة البنيوية |
| 5 | التنظيف والتبسيط |
| 6 | بوابات التدقيق والجودة والأمان |
| 7 | الجاهزية المنتجية: التثبيت والإدارة ("يثبّته طفل") |
| 8 | خارطة الطريق M0–M3 ومعايير الإغلاق |
| 9 | سجل المخاطر |
| 10 | خارج النطاق — ما لن نفعله |
| 11 | الملاحق: ADR التثبيت · مقتطفات إعداد · workflow إصدار · إضافات QA · KPIs · مراجع |

---

## 0. ملخص تنفيذي وهدف قابل للقياس

المشروع اليوم (v1.4.0) مكتمل وظيفياً عبر المراحل 1–9 + دفتر الأستاذ، ومختبَر جيداً
(44 وحدة يدوية + 134 مولّدة + 29 تكامل على PostgreSQL حقيقي + 64/64 Playwright في CI). **الفجوة ليست في الميزات بل في
التشغيل:** التثبيت الحالي يتطلب Docker/PostgreSQL يدوي، ملف `.env` بعشرات المتغيرات، `cargo run`،
`npm install`، اعتماد أجهزة يدوي، وشهادة TLS إلزامية في production. هذا تثبيت مطوّر لا تثبيت منتج.

`OPERATIONS.md §9.4` ينص صراحة: التثبيت المتكامل (PostgreSQL + الخادم + الواجهات معاً)
**"ممكن فقط إن اختير صراحةً كقرار منتج موثق"** — لذا تبدأ الخطة بقرار المالك (P1)، ثم إعادة هيكلة
وتنظيف، ثم المثبّت المتكامل.

### الهدف القابل للقياس (يُعتمد نصاً في ADR التثبيت)

> ملف `RestaurantOS-Setup.exe` واحد. نقرتان + **≤3 قرارات** من المستخدم (اللغة، اسم المطعم، كلمة مرور
> المالك). **صفر طرفية، صفر Docker، صفر `.env`، صفر كتابة عناوين IP.** من النقر حتى أول بيع نقدي
> **≤10 دقائق**. يعمل تلقائياً بعد إعادة التشغيل، وينجو من انقطاع الكهرباء، ويحدّث نفسه،
> ويُستعاد من نسخة احتياطية **من داخل الواجهة**.

**مبدأ عدم التراجع:** كل تحسين في هذه الخطة يُقبل فقط إن حافظ على:
1. سلامة البيانات أولاً، ثم الصحة المحاسبية، ثم الاستقرار، ثم الأمان (spec 26).
2. ناشر واحد (Modular Monolith) — العملاء لا يلمسون PostgreSQL أبداً.
3. كل انحراف عن خط الأساس يُسجَّل ADR **قبل** اعتماده.

---

## 1. التشخيص الحالي بأدلة من المستودع

### 1.1 نقاط القوة (تُحمى ولا تُعاد كتابتها)

| الأصل | الدليل |
|---|---|
 فصل نطاقات صحيح في الوحدات الحرجة | `orders/` `payments/` `auth/` `rbac/` `printing/` `invoices/` بنمط `service.rs / mod.rs / events.rs` (ARCHITECTURE §2) |
| سلامة مالية خادمية | `NUMERIC(12,2)` + `rust_decimal` half-up · كاتب وحيد للأرقام `recompute_totals` · idempotency فريد `(order_id, idempotency_key)` · فواتير متسلسلة بقفل صف · دفتر أستاذ مزدوج بقفل فترات (D-16) |
| اختبارات حقيقية | **44 وحدة يدوية + 134 اختبار توليد ts-rs + 29 تكامل (PG حقيقي) + 6 خصائص proptest للمال + 1 اختبار ترقية N-1 + 14 Vitest + 64/64 Playwright في CI** + cargo-llvm-cov |
| CI ناضج | fmt/test + typecheck/build + e2e + security-audit (advisory) + coverage + version-sync عبر الأغلفة الثلاثة + dependabot أسبوعي |
| أمانة تشغيلية | PITR "يُبلَّغ لا يُدّعى" (D-19) · تدريب استعادة فعلي بـ psql على قاعدة مؤقتة · قرارات D-1…D-26 موثقة |
| أداء مثبت | loadtest: قراءة 406.6 req/s ‏p95 ‏34.3ms · كتابة 403 دورة دفع بلا خطأ، ذروة ~20.9 طلب/ثانية p95 ‏1.27s عند تزامن 16 |

### 1.2 الفجوات والديون (مرتبة بالأثر على هدف المنتج)

| # | الفجوة | الدليل من المستودع | الأثر |
|---|---|---|---|
| G1 | **تثبيت مطوّر لا منتج** | README Quick start: docker + `.env` + cargo + npm · OPERATIONS §2: عشرات `ROS_*` | حاجز مطلق أمام غير التقني |
| G2 | التثبيت المتكامل غير معتمد كقرار | OPERATIONS §9.4 | يمنع البدء قانونياً بمنهجية المشروع |
| G3 | **الاستعادة فوق قاعدة حية يدوية** | OPERATIONS §5.2 (createdb/psql يدوي) | غير مقبول لمنتج؛ البنية التحتية للتحقق موجودة لكن بلا زر |
| G4 | TLS إلزامي في production بلا مسار تلقائي | OPERATIONS §8.0 (شهادة/مفتاح يدويان، نصف زوج يرفض الإقلاع) | أول إقلاع سيفشل على جهاز نظيف |
| G5 | اعتماد الأجهزة يدوي متعدد الخطوات | OPERATIONS §3 (Register → تفويض → توكن) | حاجز UX لكل محطة جديدة |
| G6 | كتابة عنوان الخادم يدوياً في كل عميل | README §3 (`http://192.168.1.10:8080`) | أخطاء شبكة لدى غير التقني |
| G7 | وكيل الطباعة يحتاج Node 20 | `tools/print-agent` | تبعية runtime إضافية على جهاز المطعم |
| G8 | ملفات خادم ضخمة بنمط غير موحّد | `backup.rs` ‏44.3KB · `ledger.rs` ‏32.5KB · `reports_center.rs` ‏30KB · `products.rs` ‏19.7KB · `shifts.rs` ‏19KB · `purchasing.rs` ‏18.6KB · `config.rs` ‏18KB | صيانة أصعب وتغطية أضعف |
| G9 | ثلاث وحدات تقارير متفرقة | `reports.rs` + `reports_center.rs` + `finreports.rs` | تشتت ملكية الكود |
| G10 | شاشات React ضخمة | `InventoryScreen` ‏20.2KB · `ReportsScreen` ‏17.1KB · `CatalogScreen` ‏15.8KB · `PurchasingScreen` ‏14.8KB | صعوبة اختبار وتعديل |
| G11 | 13 PR dependabot مفتوحة | منها **rand 0.8.8→0.9.5 (إصلاح memory-safety)** وVite 6.4.6→8.4.0 (major) وsetup-node 4→6 | دين أمني/تقني متراكم |
| G12 | لا وسوم ولا إصدارات | 0 tags · 0 releases | لا خط أساس مجمّد قبل إعادة الهيكلة |
| G13 | كلمة مرور افتراضية منشورة | README: `ChangeMe.2024` في مستودع عام | عادة سيئة حتى لنظام داخلي |
| G14 | النسخ إلى USB غير مشفرة | OPERATIONS §5.4 (pg_dump خام + SHA-256 فقط) | USB ضائع = كشف بيانات المطعم والموظفين |
| G15 | drift توثيقي | STATUS يغطي 1–6 بينما README ‏1–9 · ترقيم §6 مكرر في REMAINING-WORK · QR/Kiosk ‏(v1.1) في OPERATIONS وغائب عن README | إرباك الصيانة والوكلاء |
| G16 | عقود الأنواع يدوية | `packages/types` يُصان يدوياً مقابل Rust | خطر انحراف عقد صامت |
| G17 | فجوات مواصفة مفتوحة | 14.2 السجلات مبتور · RPO/RTO غير محددين (REMAINING-WORK §4) | سياسات تشغيل بلا قرار |
| G18 | لا تحديث تلقائي ولا توقيع | RELEASE.md §3/§5 (التوقيع خطوة مالك، الحزم لم تُبنَ) | ترقية يدوية = خطر على البيانات |

---

## 2. المبادئ الحاكمة والقرارات المطلوبة من المالك (P1–P6)

تُسجَّل في `DECISIONS.md` بالترقيم التالي المتاح (D-27+)، ويُفتح للتثبيت ADR مستقل
(الرقم التالي في `docs/adr/` — انظر الملحق A). **لا يبدأ كود M2 قبل اعتماد P1 وP2.**

| # | القرار | الحالة | المبرر |
|---|---|---|---|
| **P1** | **التثبيت المتكامل All-in-One** كوضع افتراضي (PG + خادم + تطبيقات في مثبّت واحد)، مع إبقاء وضع الخادم المنفصل كوضع متقدم | ✅ **معتمد 2026-12-06** | يحقق الهدف القابل للقياس؛ لا يخالف D1؛ يرفعه OPERATIONS §9.4 صراحةً لقرار مالك |
| **P2** | **سياسة TLS على LAN:** المثبّت يولّد CA محلية + شهادة خادم تلقائياً ويضيف CA لمخزن ثقة الجهاز | ✅ **معتمد 2026-12-06** (لا استثناء HTTP) | يحافظ على فشل-مغلق الحالي؛ البديل (HTTP موثق) مرفوض |
| **P7** *(جديد 2026-12-06)* | **الاسترجاع من قفل الأجهزة** — التدقيق وجد أن صفر أجهزة معتمدة يمنع كل الدخول بلا أي مسار API: كود استرجاع لمرة واحدة يُطبع عند التثبيت + `POST /setup/recover` يعيد تفويض جهاز مع تدقيق كامل | ✅ **معتمد** — يُنفَّذ في M2/C2 | يسد ثغرة انغلاق كامل دون إضعاف بوابة الأجهزة |
| **P8** *(جديد 2026-12-06)* | **الترخيص يبقى Proprietary** — اتساقاً مع D1 (نظام داخلي غير تجاري بلا توزيع) | ✅ **معتمد** | لا حاجة لتغيير ملف LICENSE |
| **P9** *(جديد 2026-12-06)* | **تشفير النسخ (age) اختياري موصى به** لوجهات USB/NAS، مع تحذير صريح من فقدان كلمة المرور واختبار استعادة إلزامي بعد التفعيل | ✅ **معتمد** — يُنفَّذ في M2/C1 | يغلق G14 (USB ضائع = كشف بيانات) بقرار واعٍ |
| **P3** | أولوية المنصات: **Windows أولاً** ثم Linux ثم macOS | ⏳ معلّق | أغلب عتاد POS؛ لا بناء ثلاثي متوازٍ |
| **P4** | إعادة كتابة `tools/print-agent` بـ Rust (~300 سطر: claim → TCP 9100 → mark) ودفنه في الحزمة | ⏳ معلّق | حذف تبعية Node من جهاز المطعم؛ نفس عقد ROS-PRINT-001 بلا تغيير دلالات |
| **P5** | سياسات التشغيل المفتوحة: logs دوّارة 30 يوماً · نسخة يومية + احتفاظ 14 + USB أسبوعي · RPO مبدئي 24h | ⏳ معلّق | يغلق فجوة 14.2 وRPO/RTO بقرار موثق بدل اختراع |
| **P6** | اعتماد دفعة D-1…D-19 المعلقة (خصوصاً D-11 النقص لا يمنع البيع، D-18 إغلاق المعالج) | ⏳ معلّق | يثبت الدلالات قبل التثبيت حتى لا تتغير السلوكيات أثناء النقل |

**إجراءات فورية مرافقة — منجزة (2026-12-06):**
- [x] وسم `v1.4.0-baseline` على main **ومدفوع إلى GitHub** (كان محلياً فقط).
- [x] Secret Scanning + Push Protection + Dependabot security updates مفعّلة، و**required status checks** (المهام السبع) مضافة لقاعدة `protect-main`.
- [x] إضافة هذه الوثيقة إلى `docs/INDEX.md`.

---

## 3. قرارات التقنيات: يُبقى / يُحدَّث / يُضاف / يُمنع

### 3.1 يُبقى (لا مبرر للتغيير)

| التقنية | السبب |
|---|---|
| Rust + axum 0.8 + SQLx 0.8 | أداء مثبت بالـ loadtest؛ binary واحد مثالي للدفن في مثبّت؛ عقد الاستقرار (graceful shutdown، version gate) منفذ |
| **PostgreSQL 17** | **لا انتقال إلى SQLite:** تخسر NUMERIC المالي، `FOR UPDATE SKIP LOCKED` (سبول الطباعة)، تدريب الاستعادة بـ psql، والـ ledger كله مبني عليها. الحل: **دفنها داخل الحزمة** لا استبدالها |
| Tauri 2 + React 18 + TS + Vite | خفيف؛ البنية التحتية جاهزة 3/3 أغلفة؛ NSIS/WiX مدعومان رسمياً |
| npm workspaces | يعمل؛ الانتقال إلى pnpm تحسين هامشي لا يستحق التكلفة الآن |
| بنية REST ‎`/api/v1`‎ + WS + envelope | مستقرة ومختبرة؛ لا GraphQL ولا gRPC |

### 3.2 يُحدَّث (بالترتيب، كل تحديث في فرع/PR منفصل)

| الترتيب | التحديث | ملاحظات تنفيذ |
|---|---|---|
| 1 | **rand 0.8.8 → 0.9.5** (PR #2) | يتضمن إصلاح memory-safety في 0.9.5؛ عدّل استدعاءات API (`thread_rng→rng`…) وشغّل الاختبارات؛ **أولوية أمنية** |
| 2 | actions/setup-node 4→6 + تثبيت كل actions بـ SHA | supply-chain؛ تغيير ميكانيكي |
| 3 | **Vite 6.4.6 → 8.4.0** (PR #3، major) | فرع منفصل + Playwright كامل حاجز؛ إن انكسر كثيراً تدرّج عبر 7؛ **لا يُخلط مع إعادة الهيكلة** |
| 4 | React 19 | **مؤجل واختياري** — 18 يفي بالغرض؛ لا يُزامَن مع أي عمل آخر |

### 3.3 يُضاف (مكتبات صغيرة، أثر كبير)

| إضافة | الغرض | موضع الاستخدام |
|---|---|---|
| `postgresql_embedded` (theseus-rs) أو حزمة binaries يدوية | دفن PG17 + `pg_dump`/`psql` **بنفس الإصدار** في المثبّت | installer/ |
| `mdns-sd` | إعلان `_ros._tcp` واكتشاف الخادم تلقائياً — وداعاً لكتابة IP | server + api-client (عبر Tauri command) |
| `rcgen` | توليد CA محلية + شهادة خادم عند التثبيت (P2) | installer/ |
| `windows-service` | تسجيل ros-server كخدمة Windows أصلية (تشغيل تلقائي + restart on failure) | server (feature-gated) |
| `utoipa` + `openapi-typescript` (أو `ts-rs`) | توليد `packages/types` وعقد OpenAPI من كود Rust — قتل drift ‏(G16) | server → CI codegen |
| TanStack Query | حالة الخادم في React (cache/retry/stale) فوق `api-client` بدل fetch يدوي | apps/* |
| `tracing-appender` | تدوير السجلات وحجم أقصى (يغلق 14.2 بعد P5) | server |
| `tauri-plugin-updater` + `tauri-plugin-single-instance` | تحديث تلقائي موقّع (minisign إلزامي) + منع تعدد النسخ | apps/* |
| `age` | تشفير اختياري لأرشيفات النسخ (G14) | backup/ |
| `cargo-deny` + `cargo-machete` + `knip` + `proptest` | تراخيص/ثغرات/تبعيات ميتة + اختبارات خصائص للمال | CI |

### 3.4 يُمنع (فخاخ ستُعرض علينا)

❌ إعادة كتابة بأي لغة أخرى ❌ Electron ❌ microservices / K8s ❌ SeaORM بدل SQLx
❌ offline-first / طوابير محلية (خارج خط الأساس صراحةً) ❌ multi-branch / multi-tenancy / ولاء / فوترة (D1 + spec 24)
❌ خلط React 19 + Vite 8 + إعادة الهيكلة في دفعة واحدة ❌ أي "تحسين" يلمس دلالات D-1…D-26 بلا ADR.

---

## 4. إعادة الهيكلة البنيوية

### 4.1 الخادم: توحيد نمط المجلدات لكل النطاقات

القاعدة في ARCHITECTURE §2 ممتازة لكن تطبيقها غير متسق (G8/G9). **الهدف: كل نطاق مجلد بنفس الثلاثية،
ولا ملف مصدر يتجاوز ~800 سطر** (استثناءات موثقة: مولّدات ESC/POS، ترحيلات SQL).

```
server/src/
├── core/            # config (مقسّم + تحقق مركزي)، error، response، money، time، events، audit
├── auth/            # موجودة ✓
├── rbac/            # موجودة ✓
├── catalog/         # products.rs + tables.rs + modifiers
├── orders/          # موجودة ✓
├── payments/        # موجودة ✓
├── invoices/        # موجودة ✓
├── kds/             # kds.rs → مجلد (إطلاق التذاكر يبقى مكتبة تُستدعى داخل معاملة الطلب)
├── printing/        # موجودة ✓
├── inventory/       # inventory.rs → {items, movements, consumption, warehouses}
├── purchasing/      # purchasing.rs → مجلد
├── finance/         # finreports.rs (X/Z) + ledger.rs → {xz, posting, coa, periods, trial_balance}
├── reports/         # reports.rs + reports_center.rs → {sales, products, hours, inventory, purchases, financial, export}
├── hr/              # hr.rs + shifts.rs → {employees, customers, shifts}
├── backup/          # backup.rs (44KB!) → {registry, schedule, retention, destinations, drill, pitr}
└── system/          # system.rs + install/ + settings.rs → {health, metrics, ws_hub, settings, setup}
```

**قواعد النقل (إلزامية):**
1. النقل **ميكانيكي بحت**: لا تغيير سلوك، لا تغيير مسارات API، لا تغيير مخطط. كل نقل = commit مستقل قابل للعكس.
2. الاختبارات الحالية (28+22+17) حاجز أخضر قبل وبعد كل نقل.
3. الوصول بين الوحدات عبر service APIs فقط (كما هو موثق) — يُضاف فحص CI بسيط يمنع `use crate::<domain>::` خارج service.
4. `config.rs` (18KB) → أقسام مكتوبة الأنواع + دالة تحقق واحدة تُرجع **كل** أخطاء الإعداد معاً برسائل عربية
   قابلة للعرض في واجهة (مهم لوضع المنتج: أخطاء الإعداد لا تُدفن في log).

**اختياري ومؤجل:** Cargo workspace بستيتين `ros-core` (money/time/error/response) + `ros-server`.
يبقى **ناشر واحد** (spec 26.2). لا تقسيم أكثر — هذا سقف التعقيد المسموح.

### 4.2 الواجهة

```
apps/<app>/src/
├── features/<domain>/
│   ├── components/     # قطع الشاشة (الجداول، الحوارات، النماذج)
│   ├── hooks/          # useXxxQuery / useXxxMutation فوق api-client
│   └── index.ts
└── screens/XxxScreen.tsx   # تنسيق فقط ≤ ~300 سطر
```

- `packages/api-client` يبقى طبقة النقل (auth/refresh/WS — اختُبرت حديثاً بـ 11 اختباراً ممتازاً، لا تُمس).
- فوقه TanStack Query لإدارة حالة الخادم؛ لا حالة خادم في useState يدوية بعد اليوم.
- `packages/types` **يُولَّد** من الخادم (utoipa/ts-rs) ويُفحص التطابق في CI؛ يُحذف التحرير اليدوي.
  **منفّذ جزئياً:** المغلّف (`ApiMeta` · `ApiSuccess` · `ApiFailure` · `ApiErrorBody` · `Paged`) وشرائح
  auth (`User` · `RoleRef` · `LoginResponse` · `SessionInfo`) وcatalog (`Category` · `Product` · `Modifier` ·
  `ProductDetail`) وtables (`TableStatus` · `TableRow` · `TableSection`) وshifts (`ShiftStatus` ·
  `ShiftTotals` · `Shift` · `ShiftSummary`) وinvoices (`InvoiceStatus` · `InvoiceItem` · `InvoiceSummary` ·
  `Invoice` · `InvoiceCancellation`) وorders (`OrderStatus` · `OrderType` · `OrderSource` ·
  `OrderItemStatus` · `DiscountType` · `OrderItem` · `OrderModifier` · `OrderDiscount` ·
  `OrderPaymentRef` · `OrderNote` · `Order` · `OrderListItem` · `OrderHistory`) وinventory
  (`InventoryUnit` · `MovementDirection` · `MovementRefType` · `InventoryItem` · `StockMovement` ·
  `ProductIngredient` · `Warehouse` · `WarehouseStockLevel` · `ItemStock`) وpurchasing
  (`PurchaseOrderStatus` · `Supplier` · `PurchaseOrder` · `PurchaseOrderLine` · `PurchaseOrderDetail`)
  وreports (`ReportsOverview` ونواته · `ReportGrouping` · `ReportPeriodTotals` · `SalesReport` ·
  `ProductsReport` · `HoursReport` · `InventoryReport` · `PurchasesReport` · `FinancialReport` مع
  صفوفها) وkds/printing (`KdsTicketStatus` · `KdsItemStatus` · `KdsStation` · `KdsTicketItem` ·
  `KdsTicket` · `PrintJobKind` · `PrintJobStatus` · `PrintJob` · `PrintJobLease` · `PrintJobClaim`)
  وhr (`Employee` · `Customer`) وledger (`LedgerAccountType` · `LedgerEntrySourceType` ·
  `LedgerAccount` · `JournalLine` · `JournalEntry` · `TrialBalanceRow` · `TrialBalance` ·
  `LedgerPeriod`) وbackup (`BackupKind` · `BackupStatus` · `BackupCopyStatus` ·
  `RestoreDrillStatus` · `BackupCopy` · `BackupRecord` · `BackupCreated` · `BackupSchedule` ·
  `BackupDestination` · `RestoreDrillDetails` · `RestoreDrill` · `RestoreDrillVerification` ·
  `PitrArchiver` · `PitrDrills` · `PitrStatus`) مُولَّدة بـ`ts-rs` من البنى التي **يسلسلها
  الخادم فعلاً**، مع `npm run check:types` وخطوة CI للانحراف.
  بقية الأنواع يدوية وتُولَّد تباعاً عند تحويل مساراتها
  إلى DTOs مُعرّفة في Rust.
- الشاشات الضخمة (G10) تُقسَّم بالترتيب: Inventory → Reports → Catalog → Purchasing → Ledger.

### 4.3 الأدوات

| الأداة | القرار |
|---|---|
| `tools/print-agent` | إعادة كتابة Rust (P4) → `tools/print-agent-rs` ثم حذف نسخة Node بعد تكافؤ اختبارات |
| `tools/loadtest` | تبقى كما هي (بلا تبعيات، مفيدة) |
| `scripts/package.sh` | يتوسع لوضع `suite` (المثبّت المتكامل) ولا يُستبدل |
| `installer/` **جديد** | سكربتات NSIS hooks · تسجيل الخدمة · قواعد Firewall · توليد CA/شهادة · initdb · صيانة PG المضمّن |

### 4.4 التوثيق (إصلاح drift — G15)

- [ ] STATUS.md يغطي 1–9 + دفتر الأستاذ (بدل 1–6).
- [ ] إصلاح ترقيم §6 المكرر في REMAINING-WORK.
- [ ] توحيد QR/Kiosk ‏(v1.1) بين README وOPERATIONS وAPI.md.
- [ ] مصدر واحد للحقيقة للإصدار: ملف `VERSION` + فحص CI version-sync موسّع ليشمل `server/Cargo.toml`.
- [ ] كتالوج أكواد أخطاء موحّد (ملف واحد يولّد جدول API.md).
- [ ] إضافة هذه الوثيقة إلى INDEX.md، وتحديث CHANGELOG مع كل معلم.

---

## 5. التنظيف والتبسيط (ميكانيكي، آمن، سريع)

- [ ] `cargo machete` + `knip`: حذف التبعيات/التصاديرات الميتة.
- [ ] `cargo clippy --all-targets -- -D warnings` تدريجياً (correctness/suspicious أولاً ثم pedantic انتقائياً).
- [ ] `cargo fmt` + `rustfmt.toml` موحد؛ ESLint موجود يبقى.
- [ ] **حذف ازدواجية مسار التثبيت:** في بناء المنتج، المعالج (`/setup`) هو المسار **الوحيد** لإنشاء المالك
      (D-18/D-24). يُحذف `ROS_ADMIN_PASSWORD` الافتراضي من README و`.env.example` (G13).
- [ ] `[profile.release]`: `opt-level = 3, codegen-units = 1, lto = "fat", strip = "symbols"` — binary أصغر للمثبّت.
- [ ] سياسة dependabot: دمج أسبوعي agrupado بعد CI أخضر؛ الإصلاحات الأمنية تُفصل وتُدمج فوراً؛ لا تراكم 13 PR.
- [ ] توحيد أسماء الوحدات المتفرقة (G9) ضمن النقل الميكانيكي في §4.1.
- [ ] إزالة أي كود ميت خلف أعلام قديمة (فحص `ROS_*` غير المستخدمة في config بعد التقسيم).

---

## 6. بوابات التدقيق والجودة والأمان

### 6.1 بوابات CI (الحالي → المطلوب)

| البوابة | اليوم | المطلوب |
|---|---|---|
| cargo-audit / npm audit | advisory غير حاجز | **حاجز للثغرات الجديدة High+**؛ استثناءات موثقة بتاريخ انتهاء ومبرر |
| cargo-deny + cargo-machete | **منفّذ:** سكربت مشترك `scripts/check-supply-chain.sh` + `npm run check:deny` + job مستقل `supply-chain` في CI؛ الفحوص الأربعة مذكورة صراحةً (advisories · bans · licenses · sources) و`cargo-machete` يمنع أي تبعية معلنة بلا استدعاء | يبقى؛ `knip` للواجهة |
| Secret scanning + push protection | غير مفعّل | تفعيل (مستودع عام) |
| Branch protection | غائب | required: fmt · clippy · unit+integration · e2e · audit · typecheck |
| sqlx | استعلامات وقت التشغيل (`sqlx::query`) بلا قاعدة عند البناء | **منفّذ:** job ‏`sqlx-offline` بلا خدمة PostgreSQL يبني كل الأهداف بـ`SQLX_OFFLINE=true`، ويُفشل البناء إن ظهر ماكرو `query!` بلا `server/.sqlx` |
| اختبارات الترقية | **منفّذ:** `server/tests/upgrade.rs` يبني قاعدة بمخطط N-1، يزرع طلباً مدفوعاً وسجل تدقيق، يُقلع ثنائي `ros-server` الحقيقي حتى `/system/health`، ثم يقارن بصمة البيانات ويعيد فحص القيود؛ يُشغَّل بـ`npm run test:upgrade` وخطوة مسماة في CI | يبقى مع كل ترحيل جديد |
| اختبارات المال | تكامل ممتاز | **منفّذ:** `server/tests/money_properties.rs` — ست خصائص `proptest` على الدوال التي تستدعيها المسارات (`round2` · `tax_breakdown` · `line_total` · `outstanding`): تقريب half-up مقابل أوراكل صحيح · استرداد لا يتجاوز المدفوع · تقسيم/دمج يحفظان الوحدات والمبالغ؛ `npm run test:money` وخطوة `Money properties` في CI |
| التزامن | idempotency مختبر | + سباق دفعين متزامنين بنفس المفتاح · سباق claim lease للطباعة · سباق Z متزامن |
| e2e | chromium / Linux | + تشغيل على `windows-latest` (منصة المنتج الأولى!) |
| التوقيع / SBOM | موثق كخطوة مالك | updater موقّع minisign · SBOM ‏(cargo-cyclonedx) · بيان SHA-256 مع كل مثبّت |
| تغطية | LCOV artifact | عتبة دنيا على `finance/` و`orders/` و`payments/` (≥85%) مع تقرير انحدار |

### 6.2 إضافات أمنية موجّهة

1. **تشفير النسخ (G14):** `age` بكلمة مرور من المعالج (اختياري لكن موصى به لوجهات USB/NAS)؛
   تحذير موثق: فقدان كلمة المرور = فقدان الأرشيف — يُعرض عند التفعيل.
2. **JWT secret:** يُولَّد تلقائياً عند التثبيت (32+ بايت) في ملف ACL-mحمي تحت `%ProgramData%`؛ لا يُطبع في logs أبداً.
3. **`ROS_TRUST_PROXY_HEADERS`:** يبقى فشل-مغلق كما وُثّق؛ لا يُفعّل في وضع All-in-One (لا وكيل).
4. **حماية الأسرار في التشخيص:** ملف التشخيص (§7.6) يُنقّح التوكنات/كلمات المرور/سلاسل الاتصال قبل التصدير.
5. **تثبيت actions بـ SHA** + أقل صلاحيات `GITHUB_TOKEN` في كل workflows.

---

## 7. الجاهزية المنتجية: التثبيت والإدارة ("يثبّته طفل")

### 7.1 بنية المثبّت المتكامل (وضع A — الافتراضي الجديد)

```
RestaurantOS-Setup.exe  (NSIS عبر Tauri — P3: Windows أولاً)
├── PostgreSQL 17 binaries   (initdb / postgres / pg_dump / psql — إصدار واحد مطابق)
├── ros-server.exe           → خدمة Windows (تشغيل تلقائي + Restart on failure)
├── ros-print-agent.exe      → خدمة مصغرة (P4)
├── تطبيقات POS / Admin / KDS (Tauri)
├── WebView2 Bootstrapper (offline)
└── خطوات صامتة أثناء التثبيت:
    1. initdb في %ProgramData%\RestaurantOS\data   (ليس Program Files — صلاحيات كتابة)
    2. منفذ عشوائي حر، استماع loopback-only للقاعدة، كلمة scram مولّدة
    3. JWT secret مولّد تلقائياً بملف ACL-mحمي
    4. قاعدة Firewall لمنفذ الخادم (8080 أو بديل حر) — صلاحية admin مرة واحدة
    5. CA محلية + شهادة خادم (rcgen) → CA تُضاف إلى LocalMachine Root (P2)
    6. تسجيل الخدمات + ترحيلات تلقائية عند أول إقلاع
    7. synchronous_commit = on (النجاة من انقطاع الكهرباء)
```

**لماذا هذه البنية؟**
- دفن PostgreSQL مع التطبيق نمط جاهز عبر `postgresql_embedded` (تثبيت وتشغيل محلي على الأنظمة الثلاثة) [1].
- ربط تنفيذيات/ملفات خارجية داخل حزمة Tauri عبر آلية sidecar/resources الرسمية [2].
- مثبّت Windows ‏(NSIS/WiX) مدعوم مباشرة من Tauri CLI [3] — `scripts/package.sh` يتوسع ولا يُستبدل.
- `pg_dump`/`psql` **يجب أن يُدفنا بنفس إصدار PG المضمّن** (وإلا فشل النسخ/التدريب على جهاز نظيف).

### 7.2 أول تشغيل (داخل التطبيق، لا متصفح)

1. الخدمة تعمل → المعالج يفتح **داخل تطبيق Admin**: شاشة React تستدعي نفس `/setup/initialize`
   (تُستبدل `setup_page.html` تدريجياً؛ يبقى المسار الخلفي كما هو).
2. اسم المطعم + العملة + المنطقة الزمنية + كلمة مرور المالك (≥10) → **مغلق نهائياً** (D-18 ✓).
3. أول جهاز معتمد تلقائياً (ADR-004 ✓) → شاشة POS جاهزة.

### 7.3 بقية الأجهزة (هنا يختفي التعقيد الحقيقي اليوم — G5/G6)

| اليوم | بعد الخطة |
|---|---|
| كتابة `http://192.168.1.10:8080` يدوياً | **mDNS** ‏(`_ros._tcp`) يكتشف الخادم تلقائياً؛ اختيار من قائمة إن وُجد أكثر من خادم |
| Register → نسخ device_token → تفويض إداري | الجهاز يرسل **طلب إقران** → إشعار في Admin: **"جهاز POS جديد — اعتماد؟"** بزر واحد |

**البوابة الأمنية نفسها لا تتغير** (تفويض إداري + توكن جهاز + تدقيق `security.login.device_denied`) — يتغير الـ UX فقط.
يُسجَّل هذا كتحديث UX في DECISIONS لا كتغيير دلالات.

### 7.4 TLS التلقائي (P2)

- المثبّت يولّد CA محلية (صلاحية 10 سنوات) + شهادة خادم (SANs: اسم الجهاز، `pos.lan`، IP الحالي).
- CA تُضاف لمخزن ثقة الجهاز الرئيسي؛ **المحطات الأخرى** تثق عبر: زر "تصدير شهادة الخادم" في Admin +
  ملف `.cer` يُثبَّت بنقرة على المحطة (أو سكربت مرفق في حزمة المحطة).
- تجديد الشهادة عند تغيّر IP/اسم الجهاز مهمة خلفية؛ الفشل يظهر في بطاقة الصحة (§7.6) لا كصمت.
- يبقى فشل-مغلق production كما هو: لا إقلاع بلا TLS — لكن المثبّت يضمن توفره دائماً.

### 7.5 الإدارة اليومية بلا تقني

| القدرة | التنفيذ | الأساس الموجود |
|---|---|---|
| **أيقونة Tray** beside الساعة | أخضر/أصفر/أحمر + "افتح الإدارة" + "نسخة احتياطية الآن" + "ملف تشخيص" بضغطة | `/system/health` + `/system/metrics` |
| **بطاقة صحة في Settings** | مساحة القرص · آخر نسخة ونتيجتها · الطابعة/السبول · الأجهزة · انحراف الساعة (يكسر JWT) · حالة الشهادة | بطاقة النظام الحالية تُوسّع |
| **استعادة موجّهة من الواجهة (G3)** | اختيار أرشيف → تحقق SHA-256 → استعادة لقاعدة مؤقتة (نفس آلية drill!) → فحص مخطط/عدد صفوف → **نسخة أمان للحالية** → تبديل → إعادة تشغيل الخدمة → تحقق بعدي. صلاحية `system.backup` + تدقيق كامل | **منفذة ✓** — `POST /system/backups/{id}/restore` (نسخة أمان إلزامية + تبديل ذري) + حوار الاستعادة في Admin (OPERATIONS §5.2) |
| **جدولة نسخ افتراضية** | مفعّلة من التثبيت: يومي + احتفاظ 14 (يحترم D-17: لا جدولة بلا احتفاظ) | schedule/retention/destinations منفذة ✓ |
| **تنبيهات فشل النسخ** | لافتة حمراء في الإعدادات (موجودة) + إشعار Tray | `ROS_ALERT_WEBHOOK` يبقى للخارجي الاختياري |
| **إلغاء التثبيت** | خيار صريح: "الاحتفاظ بالبيانات" (افتراضي) أو حذف كامل بتأكيد مزدوج | جديد — installer hooks |

### 7.6 التحديث التلقائي (G18)

**التطبيقات (POS/Admin/KDS):**
- `tauri-plugin-updater` + `latest.json` على GitHub Releases [4]، **توقيع minisign إلزامي** [5].
- التحديث يُعرض داخل التطبيق بزر "تحديث الآن"؛ لا تحديث صامت أثناء وردية مفتوحة (يُؤجل مع تذكير).

**الخادم + القاعدة:**
1. تحميل binary جديد موقّع → 2. `pg_dump` تلقائي قبل أي استبدال → 3. استبدال → 4. إعادة تشغيل →
5. **version gate الموجود** يرفض المخطط الأحدث → 6. rollback للـ binary القديم عند فشل الإقلاع.
- ترحيلات لا تُعكس (forward-only) تُسبق بنسخة إلزامية وتُعرض رسالة "لا تراجع بعد هذه النقطة" بوضوح.
- **فخ معروف يجب اختباره:** عيب NSIS في Tauri v2 — الـ sidecar قد لا يُستبدل عند إعادة التثبيت/الترقية [6].
  بند QA إلزامي: "ترقية فوق تثبيت قائم" (§7.8).

**التوقيع (Windows):** بدون شهادة يظهر SmartScreen. خيارات: Azure Trusted Signing (~10$/شهر — تُراجع
الأهلية الحالية) أو شهادة Authenticode تقليدية. Linux بلا توقيع إلزامي؛ macOS مؤجل مع P3.

### 7.7 أوضاع النشر الثلاثة (تُوثَّق في OPERATIONS)

| الوضع | لمن | الحالة |
|---|---|---|
| **A. All-in-One** — جهاز واحد: خادم + قاعدة + تطبيقات | المطعم الصغير — **الافتراضي الجديد (P1 معتمد)** | يُبنى في M2 |
| B. خادم منفصل + محطات | مطعم بعدة أجهزة | موجود اليوم — يبقى "متقدم" بلا تغيير |
| C. Docker / Linux | تقني / مطعم بمسؤول IT | **جزئي**: `docker-compose.yml` يوفّر PostgreSQL فقط؛ الخادم نفسه غير محوّلَ (بلا Dockerfile) — إنحتَه لاحقاً اختياري |

### 7.8 قائمة قبول "الطفل" (تُضاف إلى RELEASE.md §4 — الملحق D)

جهاز Windows نظيف (VM بلا أي أدوات مطوّر):

- [ ] تثبيت ← إعادة تشغيل ← بيع نقدي حتى الإيصال: **صفر أوامر طرفية في السيناريو كله**.
- [ ] ≤3 قرارات بشرية أثناء التثبيت (اللغة/اسم المطعم/كلمة المالك) + نقرة UAC واحدة.
- [ ] `POST /system/backups/{id}/verify-restore` يعيد `passed` على الجهاز النظیف.
- [ ] **قطع الكهرباء أثناء البيع** ← إعادة التشغيل: لا فقدان بيانات (PG ‏WAL + synchronous_commit).
- [ ] ترقية فوق تثبيت قائم (فخ sidecar ‏[6]) ← البيانات سليمة والإصدار الجديد يعمل.
- [ ] محطة ثانية: تثبيت POS فقط ← اكتشاف mDNS ← إقران بزر من Admin ← بيع.
- [ ] استعادة موجّهة من الواجهة تعيد النظام لحالة سابقة بنجاح.
- [ ] إلغاء تثبيت مع "الاحتفاظ بالبيانات" ← إعادة تثبيت ← البيانات تعود.
- [ ] المثبّت عربي RTL، وكل رسائل الخطأ عربية مفهومة (لا stack traces).
- [ ] سيناريوهات عدائية: قرص ممتلئ · منفذ مشغول (المنفذ العشوائي) · مضاد فيروسات (التوقيع) · مستخدم غير admin للتشغيل اليومي.

---

## 8. خارطة الطريق M0–M3 ومعايير الإغلاق

> كل معلم يُغلق باختبارات تكامل جديدة + تحديث STATUS.md وCHANGELOG.md (قاعدة المشروع).
> التقدير لعمل فردي مركّز؛ يُعدّل حسب الواقع. **الترتيب صارم: M1 لا يضيف ميزات، M2 لا يعيد هيكلة.**

| المعلم | المدة | المحتوى | معيار الإغلاق |
|---|---|---|---|
| **M0 — قرارات وتثبيت الأساس** | أسبوع 1 | P1–P6 كـ ADRs/قرارات · وسم baseline · دمج rand + setup-node · Branch protection + secret scanning · إغلاق D-1…D-19 | main محمي · PRs الأمنية مدموجة · القرارات موثقة في DECISIONS |
| **M1 — تنظيف وإعادة هيكلة** | أسبوعا 2–3 | §4 + §5 كاملاً · بوابات §6 (deny/clippy/sqlx-offline/upgrade-tests/proptest) · Vite 8 في فرع منفصل · توليد الأنواع/OpenAPI | كل النطاقات بنمط موحد · لا ملف >~800 سطر · CI أخضر بالكامل · صفر تحذيرات clippy · صفر تغيير سلوك (الاختبارات نفسها تمر) |
| **M2 — المثبّت المتكامل** | أسابيع 4–7 | PG مضمّن + خدمة Windows + CA تلقائية + معالج داخل Admin + mDNS + إقران بزر + print-agent بـ Rust + Tray + جدولة نسخ افتراضية | قائمة قبول "الطفل" (§7.8) تمر على جهاز نظيف **بلا توقيع بعد** |
| **M3 — منتج مكتمل** | أسبوعا 8–9 | استعادة من الواجهة · تشفير النسخ · تحديث تلقائي موقّع · توقيع Windows · e2e على Windows · تدريب استعادة آلي أسبوعي · لقطات نهائية | جهاز نظيف **موقّع** يجتاز §7.8 كاملة + سباق الترقية · وسم **v1.5.0** |

**سياسة الإصدار:** إعادة الهيكلة والتنظيف لا ترفع الإصدار الرئيسي (سلوك محفوظ). المثبّت المتكامل
إضافة كبيرة → **1.5.0**. أي تغيير دلالات مستقبلاً يتطلب ADR وقد يرفع الرئيسي.

### 8.1 سجل التقدّم — M1-ب: تفكيك شاشات `apps/admin` ✅ مكتمل

**النمط الملزم:** الشاشة تملك الحالة والطلبات والكتابة؛ `screens/<name>/` عرضي بـprops فقط.
**شرط كل خطوة:** تغطية e2e للشاشة **قبل** التفكيك، ثم commit مستقل بلا تغيير سلوك.

| الشاشة | قبل | الآن | حالات e2e |
|---|---|---|---|
| Settings (877 سطراً — أكبر ملف في الواجهة) | 877 | **148** | إعدادات موجودة |
| Inventory | 484 | **354** | 4 |
| Catalog | 433 | **260** | 7 |
| Reports | 376 | **109** | 1 |
| Ledger | 360 | **181** | 6 (منها "عرض فقط" بدون `ledger.post` + 403) |
| Purchasing | 357 | **259** | 1 |
| Users | 357 | **229** | 8 (مشروع `roles`) |
| Employees | 318 | **178** | 5 |
| Shifts | 267 | **134** | 4 |
| Devices | 258 | **197** | 5 |
| Invoices | 247 | **113** | 5 (منها بوابة `canRefund` + 403) |
| Customers | 242 | **141** | 4 |
| Orders | 198 | **102** | 4 |

- **لا شاشة تتجاوز الآن ~354 سطراً** (كانت 13 شاشة بين 198 و877).
- **e2e:** 17 → **64 حالة** في 19 ملفاً، مع مشاريع Playwright مستقلة لكل شاشة واعتماديات صريحة
  (`orders` قبل `invoices`، و`invoices` بعد `reportscenter` و`roles`).
- **بوابتا الصلاحيات مغطاتان:** `canRefund` في الفواتير (زر غائب + 403) و`canPost` في الدفتر
  (بطاقة "عرض فقط" بلا زر ترحيل + 403) — كلتاهما بجلسة دور محدود وليس بتقدير.
- **البوابات قبل كل commit:** `lint` 0/0 · `typecheck` 0 · `build` 0 · e2e أخضر.
- **مكسب جودة غير مطلوب صراحةً لكنه جاء مع التغطية:** أسماء وصول (`aria-label`) لأزرار الأيقونات
  والفلاتر، و`role="group"` للصفوف غير الجدولية، وإثبات غياب زر الإلغاء لدور بلا `payments.view`.

**M1-أ (الخادم) — بدأ بـ`ledger`:** 1024 سطراً → `ledger/{posting 388, journal 316, coa 156, periods 102,
trial_balance 92, mod 56}`. نقل ميكانيكي: `mod.rs` وحدها تربط الـrouter وتعيد تصدير السطح العام،
فبقيت المسارات الخارجية كما هي (`crate::ledger::post_payment` و9 مواضع أخرى لم تُمس)، وحُرّاس
الصلاحيات (`ledger.view` / `ledger.post` / `ledger.close`) والاستعلامات منقولة حرفياً بلا تغيير سلوك.

**ثم `kds`:** 471 سطراً → `kds/{status 213, tickets 134, fire 114, mod 33}`، و`crate::kds::fire_items`
بقي بمساره لموضعي الاستدعاء في `orders` (الإطلاق وإعادة الإطلاق).

**ثم `hr`:** 683 سطراً → `hr/{employees 347, customers 291, common 37, mod 40}`؛ الحراس والمسارات
وسجلات التدقيق منقولة حرفياً، والفرق الوحيد أن `common` صار ملكاً صريحاً للدوال المشتركة.

**ثم `shifts`:** 616 سطراً → `shifts/{api 334, totals 181, record 89, mod 37}`؛ معادلة النقد المتوقع
وقفل الصف عند الفتح/الإغلاق ونشر `shifts.*` بلا تغيير.

**ثم `tables`:** 346 سطراً → `catalog/tables.rs` (نقل بـ`git mv` بلا تعديل سطر)، مع إبقاء المسار القديم
بإعادة تصدير في `lib.rs`.

**ثم `system`:** 410 سطراً → `system/{ws 186, metrics 165, mod 53, health 27}`؛ الـrouters العامة
(`open_router`/`protected_router`) ودورة تقليم الجلسات بقيت في `mod.rs` بنفس الأسماء، ومصادقة
WebSocket وإعادة التحقق الدورية بلا تغيير.

**ثم `config`:** 437 سطراً → `config/{sections 200, mod 162, tests 118, validation 115, env 48,
environment 31}`. أقسام مكتوبة الأنواع (`HttpSection`/`AuthSection`/`RuntimeSection`) + **تحقق واحد يجمع كل
الأخطاء** في تقرير عربي مرقّم بدل التوقف عند أول خطأ؛ `Config` بقي مسطحاً فلم يُمس أي مستهلك.
`ROS_ENV` غير الصالح يُبلّغ عنه ويُفترض `production` أثناء الفحص (فشل مغلق).
هذا البند يغيّر **شكل تقرير الفشل** فقط (مطلوب صراحةً في §4.1-4)، وكل القواعد كما هي، مع اختبار يثبت جمع
مشكلتين في تقرير واحد.

**مراجعة نقدية لآخر تفكيك (Orders):** حُذف تكرار بادج الحالة و`STATUS_TONE` بين الجدول والحوار
(`OrderStatusBadge` واحد)، وأزيل `String()` زائد قبل `formatMoney` (يقبل رقماً)، ودُمجت `changeStatus`/
`changeSource` في `changeFilter` واحد، ونُقل `PAGE_SIZE` من وحدة العرض إلى الشاشة لأنه حجم طلب لا عرض.

**انتهى تفكيك ملفات النطاقات في الجذر:** `ledger` · `kds` · `hr` · `shifts` · `system` · `tables` · `install`
كلها مجلدات بنفس النمط، والسطح العام محفوظ بإعادة التصدير.

**`orders/` فُكّك:** `mod.rs` 1842 → `mod` 190 (المساعدات المشتركة + router) · `lifecycle` 522 ·
`structure` 386 · `items` 259 · `adjustments` 212 · `payload` 177 · `dto` 113 · `queries` 112،
مع إعادة تصدير السطح العام كي تبقى `orders::{router, NewItemInput, create_order_core,
load_order_payload}` كما هي.

**`rbac/` فُكّك:** `mod.rs` 1244 → `mod` 57 (الـrouter فقط) · `users` 619 · `roles` 282 ·
`overrides` 148 · `audit` 121 · `guards` 72 (الحراس الثلاثة المشتركة: `assert_can_grant`،
`assert_not_last_owner`، `validate_pin`)، مع بقاء `rbac::{router, public_router, middleware,
app_type, devices}` كما هي فلم يتغير أي مستهلك خارجي.

**`catalog/inventory` فُكّك:** `inventory.rs` 1090 → `mod` 69 (الـrouter + `actor` المشترك) ·
`items` 402 · `warehouses` 257 · `ledger` 236 · `ingredients` 106 · `movements` 88، مع إعادة تصدير
`inventory::{post_movement, post_movement_in, default_warehouse_id, resolve_warehouse,
reverse_for_order, consume_for_order}` كي تبقى مواضع الاستدعاء في `purchasing` و`orders.lifecycle`
و`payments.service` و`invoices` كما هي.

**`printing/` فُكّك:** `mod.rs` 1050 → `handlers` 540 · `spool` 197 · `payloads` 180 ·
`enqueue` 127 · `mod` 48 (والـ`escpos.rs` لم يُمس)، مع إعادة تصدير
`printing::{enqueue, enqueue_kitchen, enqueue_receipt, claim, ClaimedJob}` كي تبقى مواضع الاستدعاء
في `orders` و`payments` و`reports::financial` و`lib.rs` كما هي. قاعدة الحجز الواحد (ROS-PRINT-001)
صارت محصورة في `spool.rs`.

**`auth/` فُكّك:** `mod.rs` 815 → `mod` 135 (إعادة التصدير + الـrouters + اختبارات الحدّ) ·
`login` 224 · `sessions` 202 · `rate_limit` 201 · `profile` 52 · `bodies` 48 (و`service.rs` 733 لم يُمس)،
مع إعادة تصدير `auth::{router, protected_router, auth_rate_limit_mw, rbac_user_profile}` وكل
الـDTO كي تبقى مواضع الاستدعاء في `lib.rs` و`rbac` و`main.rs` و`tests/integration.rs` كما هي.

**بوابة `proptest` للمال منفّذة:** `server/tests/money_properties.rs` تختبر `round2` · `tax_breakdown` ·
`line_total` · `outstanding` بخصائص عشوائية (تقريب half-up، استرداد ≤ مدفوع، تقسيم/دمج)، وخطوة مسماة في CI.

**توليد الأنواع بدأ:** مغلّف الـAPI (`ApiMeta` · `ApiSuccess` · `ApiFailure` · `ApiErrorBody` · `Paged`)
وشرائح auth (`User` · `RoleRef` · `LoginResponse` · `SessionInfo`) وcatalog
(`Category` · `Product` · `Modifier` · `ProductDetail`) وtables
(`TableStatus` · `TableRow` · `TableSection`) وshifts (`ShiftStatus` · `ShiftTotals` · `Shift` ·
`ShiftSummary`) وinvoices (`InvoiceStatus` · `InvoiceItem` · `InvoiceSummary` · `Invoice` ·
`InvoiceCancellation`) وorders (`OrderStatus` · `OrderType` · `OrderSource` · `OrderItemStatus` ·
`DiscountType` · `OrderItem` · `OrderModifier` · `OrderDiscount` · `OrderPaymentRef` · `OrderNote` ·
`Order` · `OrderListItem` · `OrderHistory`) وinventory (`InventoryUnit` · `MovementDirection` ·
`MovementRefType` · `InventoryItem` · `StockMovement` · `ProductIngredient` · `Warehouse` ·
`WarehouseStockLevel` · `ItemStock`) وpurchasing (`PurchaseOrderStatus` · `Supplier` · `PurchaseOrder` ·
`PurchaseOrderLine` · `PurchaseOrderDetail`) وreports (`ReportsOverview` · `ReportGrouping` ·
`ReportPeriodTotals` · `SalesReport` · `ProductsReport` · `HoursReport` · `InventoryReport` ·
`PurchasesReport` · `FinancialReport`) وkds/printing (`KdsTicketStatus` · `KdsItemStatus` ·
`KdsStation` · `KdsTicketItem` · `KdsTicket` · `PrintJobKind` · `PrintJobStatus` · `PrintJob` ·
`PrintJobLease` · `PrintJobClaim`) وhr (`Employee` · `Customer`) وledger/backup (`LedgerAccount` ·
`JournalEntry` · `TrialBalance` · `LedgerPeriod` · `BackupRecord` · `BackupSchedule` ·
`BackupDestination` · `RestoreDrill` · `PitrStatus` …) وX/Z (`FinWindowReport` · `ZReport`)
وsystem (`Health`) وأجهزة/تدقيق (`Device` · `AuditLogEntry`) ومدفوعات (`PaymentMethod` ·
`PaymentResult`) وقناة الجهاز QR/Kiosk (`DeviceMenu` · `DeviceMenuCategory` · `DeviceMenuItem` ·
`DeviceMenuModifier` · `DeviceMenuLink` · `DeviceOrderStatus`) مُولَّدة بـ`ts-rs` ومفحوصة ضد
الانحراف في CI — **123 توليداً**؛ بقية الأنواع تُنقل تدريجياً.

**Vite 8 تمّت في فرع `chore/vite-8`:** `vite` 8.4.1 و`@vitejs/plugin-react` 6.3.1 في التطبيقات الخمسة،
بلا تغيير إعدادات (نفس `target es2022` والمنافذ)، ومع `vitest` 5.1.2 صارت الشجرة كلها على Vite واحد
(كانت نسخة vitest القديمة تجرّ Vite 5)، والحاجز **e2e 63/63** أخضر مع كروم المثبّت.

**DTOs الإعدادات والمقاييس مولّدة أيضاً:** `Settings` (الحقول العشرة كما يرسلها الخادم) و
`Metrics` مع `MetricsDevices` · `MetricsBackups` · `MetricsPrintJobs` · `MetricsLedger`
و`HostSnapshot`/`HostLoadAverage`/`HostDisk` — **134 توليداً**، والواجهة المحلية في
`screens/settings/types.ts` صارت إعادة تصدير فقط.

**`knip` منفَّذ:** `npm run knip` + خطوة CI بعد `lint`، بمداخل صريحة لأدوات `tools/`؛
أزال اعتمادية `lucide-react` غير المعلنة في تطبيقين وحزمة من الصادرات/الأنواع الميتة.

**M1 مكتمل:** كل شرائح `packages/types` مولّدة (134) ومفحوصة ضد الانحراف، وVite 8 مدموج،
والبوابات (deny/offline/proptest/upgrade/clippy/knip/ts-rs) في CI.

**تنظيف ما بعد التوليد:** `Settings` صارت بنية واحدة للقراءة والكتابة (لا `UpdateSettingsBody`
مكرّرة)، وحُذفت `DeviceOrderResult` اليدوية لصالح `Order` المولّدة، وملفات إعادة التصدير الوسيطة
(`settings/types.ts`) أُزيلت، وشاشة الإعدادات تعرض الاسم القانوني/العنوان/الهاتف/البريد.

### 8.2 تحديث 2026-12-06 — تدقيق منتجي شامل واعتماد القرارات وتفصيل M2

جولة تدقيق ثلاثية (الخادم · الواجهات الخمس والحزم · CI والتغليف والمستودع) أنتجت قائمة عيوب
مؤكدة، ثم اعتمد المالك P1+P2+P7–P9. خارطة التنفيذ الجديدة (تُفصِّل M2 ولا تغيّر M3):

| المرحلة | المحتوى | المعيار |
|---|---|---|
| **A — حوكمة المستودع** (منجزة) | حمايات GitHub الأربعة + required checks + تثبيت الأدوات (rust-toolchain/.nvmrc/SHA-pin للأctions + Cargo.lock لأغلفة Tauri) + تنظيف 13 PR dependabot + دفعة drift توثيقي | ✅ الحمايات منجزة؛ البقية قيد التنفيذ |
| **B — دفعة العيوب المكتشفة** | QR/Kiosk بلا CSS وبعملة مثبتة وبلا عرض خطأ · حفظ عنوان الخادم عند فشل الفحص · `APP_TYPES` ينقصها qr/kiosk · fail-closed يقبل الأسرار المنشورة صراحةً · حد 10 أحرف غير مفروض · تحذيرات الإعداد قبل تهيئة logging · تصادم اسم ملف النسخة · كلمة مرور psql في argv · كود ميت | 16+ عيباً إصلاحاً مع اختبارات |
| **C1 — الخادم كمنتج** | release profile كامل · أدلة بيانات/إعداد صراحة · سجلات ملفية دوّارة · **PG مضمّنة + pg_dump/psql متطابقة** (postgresql_embedded) · خدمة الواجهات المبنية من الخادم (ServeDir) · `/`→المعالج · استعادة موجّهة من الواجهة · تقليم وجهات النسخ · جدولة مفعّلة افتراضياً · تشفير age (P9) | خادم واحد بلا Docker/.env يخدم الواجهات |
| **C2 — اكتشاف وإقران** | mDNS `_ros._tcp` · إقران بزر واحد مع إشعار حي في Admin · **استرجاع قفل الأجهزة (P7)** | محطة ثانية بلا كتابة IP |
| **C3 — TLS تلقائي (P2)** | CA محلية rcgen + ثقة الجهاز + تصدير `.cer` + تجديد خلفي وبطاقة صحة | فشل-مغلق يُشبَع تلقائياً |
| **C4 — المثبّت** | **أول بناء فعلي لأغلفة Tauri** + single-instance/tray/autostart · hooks NSIS · initdb · خدمة Windows · جدار حماية · WebView2 offline · إلغاء يُبقي البيانات | قائمة §7.8 (بلا توقيع) على جهاز نظيف |

**نتائج تدقيق بارزة سُجِّلت هنا لعدم ضياعها:** التدقيق وجد **82 من 109 commits غير مدفوعة** (دُفعت
اليوم `55ab07a` + الوسم)؛ أغلفة Tauri لم تُبنَ قط ولا يترجمها CI؛ لا workflow إصدار ولا حزمة مبنية
يوماً؛ فرع TLS والإيقاف الرشيق بتغطية صفرية؛ `AuditActor` مكرر 45 مرة؛ ترقيم صفحات يدوي في 17
معالجاً؛ ~82 استجابة غير مكتوبة الأنواع؛ Admin مشترك بـ WebSocket بلا معالج (لا يسمع الأحداث)؛
و25 loader يدوياً في الواجهات (مرشّحة لـ TanStack Query في مسار U الموازي).

### 8.3 الخطة التنفيذية الشاملة إلى v1.5.0 «منتج مكتمل» — 2026-12-07

> **الخارطة الحية الموحَّدة انتقلت إلى `docs/MASTER-PLAN.md`** (من الحالة الراهنة حتى v1.7.0،
> محدَّثة بالحالة: 1.1 منجزة · P7 منجزة على `feat/c2-discovery` · القرارات كلها موقّعة D-28…D-32).
> هذا القسم يحفظ اللقطة الأصلية كما وُلّدت.

تُبنى على منهجية هذه الوثيقة نفسها (قرارات قبل كود · ADR قبل أي انحراف · PR واحد = concern واحد ·
بوابات خضراء قبل الدمج). **الحالة عند صياغتها:** M0/M1/A/B منجزة، C1 شبه مكتملة، C4 بدأت.

> **تحديث الحالة (2026-12-07، مُتحقق منه من CI):** الخطوة 1.1 أدناه **منجزة** — تشغيل الإصدار
> [47838360804](https://github.com/Uploading-00/Restaurant-OS-new/actions/runs/47838360804) أخضر
> (15m46s) على `c367148` وأنتج artifact ‏`restaurantos-suite-installer` (أول Setup.exe غير موقّع)،
> وCI أخضر على `main` عند `2356939`. لا GitHub Release منشور بعد — النشر يبقى بوابة M3 (المسار 3).

#### Sprint 0 — جلسة قرارات واحدة (المالك، ~ساعة) — ✅ **اعتمدها المالك كاملاً في 2026-12-07**

سُجّلت في DECISIONS.md (جدول P-series) كـ **P3–P6 + P10–P14**:

| القرار | التوصية الجاهزة للاعتماد |
|---|---|
| **P3** | Windows أولاً → Linux → macOS |
| **P4** | نعم — وكيل الطباعة بـRust (~300 سطر، نفس عقد ROS-PRINT-001) يُدفن في الحزمة |
| **P5** | سجلات 30 يوماً · نسخة يومية + احتفاظ 14 · USB أسبوعي · RPO مبدئي 24h |
| **P6** | اعتماد D-1…D-19 كما نُفّذت (محافظ وموثق وقابل للعكس) |
| **W4-2 COGS** | المتوسط المرجّح المتحرك + ترحيل آلي عند الإتمام — يُجدول بعد 1.5.0 |
| **W4-3 الضريبة** | المرحلتان أ (تجاوز لكل منتج) + ب (تقرير حسب المعدل) — بعد 1.5.0 |
| **W4-4 شاشة العميل** | رمز اقتران 6 أرقام/5 دقائق كمواصفة (يغلق D-21) — البناء بعد التشغيل الميداني |
| **W4-1 الولاء** | تأجيل — يتعارض مع spec 24؛ الاعتماد لاحقاً يتطلب تعديل نطاق موثقاً |
| **W4-5 النادل** | تأكيد التأجيل (مغطى داخل POS) |

#### المسار 1 — قلب المنتج (ترتيب صارم، لا تخطّي)

| الخطوة | المحتوى | الإغلاق |
|---|---|---|
| **1.1 إصلاح بناء الإصدار** ✅ **منجزة** | حقن موارد الـsuite بمسارات مطلقة في merge config مولَّد (`c367148`) | أول artifact غير موقّع أخضر (تشغيل 47838360804) |
| **1.2 C2: اكتشاف وإقران واسترجاع** (أسبوع) | 1) معالج WebSocket في Admin (التدقيق وجده غائباً — شرط الإشعار الحي) 2) mDNS: إعلان `_ros._tcp` بـ`mdns-sd` + اكتشاف في شاشة الدخول (Tauri command) — وداعاً لكتابة IP 3) إقران بزر واحد: تسجيل جهاز → إشعار حي في Admin → زر اعتماد (نفس البوابة الأمنية بلا تخفيف) 4) P7: كود استرجاع لمرة واحدة يُولَّد عند التثبيت (hashed + يُعرض مرة واحدة) + `POST /setup/recover` بتدقيق كامل وrate-limit | اختبارات تكامل للاسترجاع والإقران + e2e «محطة ثانية بلا IP» + تحديث API/WEBSOCKET/OPERATIONS |
| **1.3 C3: TLS تلقائي** (أسبوع) | `rcgen`: CA محلية + شهادة خادم (SANs: localhost/127.0.0.1/IP/اسم mDNS) → إضافة CA لمخزن ثقة LocalMachine (نقرة UAC الوحيدة) → تصدير `.cer` للمحطات → تجديد خلفي + بطاقة صحة TLS في Settings؛ الفشل-مغلق كما هو | وحدة توليد الشهادات + تكامل إقلاع HTTPS + e2e عبر https + OPERATIONS §8 |
| **1.4 إكمال C4: المثبّت** (أسبوعان) | دفن PG17 + pg_dump/psql بإصدار مطابق داخل الحزمة (بلا تنزيل أول تشغيل) + فحص تطابق الإصدار عند الإقلاع (R9) · إكمال hooks.nsh: توليد JWT secret + كلمة PG + كود P7 (helper بـRust بدل TODO) · تثبيت CA · خدمة Windows · Firewall · WebView2 offline · Admin: tray + single-instance + autostart · معالج عربي RTL بـ≤3 قرارات · إلغاء التثبيت يُبقي البيانات افتراضياً · تفعيل افتراضي: نسخ يومية + احتفاظ 14 + سجلات 30 يوماً (P5) | قائمة §7.8 كاملة بلا توقيع |
| **1.5 QA ‏§7.8 على جهاز Windows نظيف** (أسبوع) | VM بلا أدوات مطوّر: تثبيت→إعادة تشغيل→بيع نقدي حتى الإيصال بصفر طرفية · قطع كهرباء أثناء البيع · ترقية فوق تثبيت (فخ sidecar ‏R2) · محطة ثانية mDNS+إقران · استعادة موجّهة · إلغاء→إعادة تثبيت→البيانات تعود · قرص ممتلئ/منفذ مشغول/مستخدم غير admin | **بوابة دخول M3** |

#### المسار 2 — ديون سلوك-محفوظ (يوازي المسار 1؛ PR منفصل دائماً)

| البند | الحجم | الحاجز |
|---|---|---|
| وكيل الطباعة بـRust (P4) | ~300 سطر + خدمة في المثبّت | e2e الطباعة نفسه ضد TCP stub |
| TanStack Query بدل 25 loader يدوياً | شاشة-بشاشة، البدء بـAdmin | e2e كل شاشة قبل/بعد |
| توحيد `AuditActor` (مكرر 45×) | نقل ميكانيكي | الاختبارات نفسها تمر |
| مساعد ترقيم موحّد (17 معالجاً) | ميكانيكي | اختبار ثبات الصفحات موجود |
| ما تبقى من استجابات `json!` → أنواع ts-rs | تدريجي | بوابة drift في CI |

**قاعدة:** لا يُخلط أي بند هنا مع ميزة أو ترقية تبعية في PR واحد.

#### المسار 3 — M3: الإصدار الموقّع (أسبوعان)

1. **التوقيع:** قرار المالك — Azure Trusted Signing (~10$/شهر) أو شهادة Authenticode؛ بدونه SmartScreen يحجب المثبّت.
2. **تحديث تلقائي:** `tauri-plugin-updater` + مفاتيح minisign + `latest.json` على Releases · زر «تحديث الآن» · **لا تحديث صامت أثناء وردية مفتوحة**.
3. **تحديث الخادم:** binary موقّع → pg_dump إلزامي → استبدال → version gate → rollback مُختبَر عند فشل الإقلاع (R10).
4. **تدريب استعادة أسبوعي آلي** + إنذار أحمر عند الفشل (الجدولة موجودة — أضف مهمة drill).
5. e2e على windows-latest في workflow الإصدار + SBOM + SHA256SUMS + لقطات نهائية.
6. **وسم v1.5.0 ونشر Release** — بعد اجتياز §7.8 كاملة **موقّعاً**.

#### المسار 4 — ما بعد 1.5.0 (W4 المعتمد؛ كل بند ADR + ترحيل جديد فقط)

| الترتيب | البند | الإصدار |
|---|---|---|
| 1 | COGS بالمتوسط المرجّح + قيد آلي (5000/1200) داخل معاملة الإتمام + هامش ربح في التقرير المالي | 1.6.0 |
| 2 | الضريبة أ+ب (تجاوز المنتج + تقرير حسب المعدل) | 1.6.0 |
| 3 | شاشة العميل برمز الاقتران (بعد أسبوعي تشغيل ميداني) | 1.7.0 |
| 4 | PITR مع PG المضمّنة + RPO/RTO نهائي ببيانات حقيقية | قرار لاحق |
| 5 | سياسات backoff/اكتشاف الطابعات + توجيه فعلي لكل محطة | قرار لاحق |
| — | الولاء/النادل/Offline/فروع متعددة | **خارج النطاق حتى إشعار آخر (D1)** |

#### الجدول الزمني (فرد مركّز + وكلاء)

| الأسبوع | 1 | 2 | 3 | 4 | 5 | 6 | 7–8 |
|---|---|---|---|---|---|---|---|
| المسار 1 | قرارات + إصلاح release (منجز مبكراً) | C2 | C3 | C4 | C4 + QA نظيف | M3 توقيع/updater | **v1.5.0** |
| المسار 2 | — | print-agent Rust | TanStack (Admin) | AuditActor/ترقيم | أنواع متبقية | — | — |

#### تعريف «انتهينا» لـ v1.5.0 (KPIs الملحق E)

**≤10 دقائق** حتى أول بيع · **≤3 قرارات** + نقرة UAC · **صفر طرفية** · تدريب الاستعادة الأسبوعي 100% ·
ترقية فوق تثبيت بلا فقدان بيانات · استعادة موجّهة ≤5 دقائق · clippy ‏0 / ثغرات High+ غير مستثناة 0.

#### الإجراءات الفورية (محدَّثة بعد التحقق من CI)

1. ~~إصلاح `release.yml`~~ **منجزة مبكراً** — أول artifact غير موقّع أخضر (تشغيل 47838360804 على `c367148`).
2. ~~اعتماد جدول Sprint 0~~ ✅ **اعتمد كاملاً في 2026-12-07** — سُجّل P3–P6 + P10–P14 في DECISIONS.md.
3. `feat/c2-discovery` مفتوحة في worktree منفصل (الشجرة المشتركة تبقى للجلسة الموازية) — البدء بأجزاء
   C2 **الخادمية** أولاً (P7 `POST /setup/recover` + إعلان mDNS) لتفادي تصادم ملفات admin الأمامية مع
   إعادة التطوير غير المدمجة بعد؛ معالج WS في Admin يأتي بعد هبوطها.

---

## 9. سجل المخاطر

| # | الخطر | الاحتمال/الأثر | التخفيف |
|---|---|---|---|
| R1 | Vite major يكسر البناء | متوسط/متوسط | فرع منفصل + e2e حاجز؛ تدرّج عبر 7 عند الحاجة؛ لا يمتزج بإعادة الهيكلة |
| R2 | ترقية NSIS لا تستبدل sidecar [6] | معروف/عالي | اختبار "ترقية فوق تثبيت" بند QA إلزامي في M3؛ سكربت hooks يعالج الاستبدال صراحةً |
| R3 | WebView2 يرفض الشهادة الذاتية | متوسط/عالي | CA إلى LocalMachine Root عند التثبيت (نقرة UAC الوحيدة)؛ تصدير `.cer` للمحطات؛ بطاقة صحة تكشف الفشل |
| R4 | حجم المثبّت (~100–150MB مع PG) | مؤكد/منخفض | مقبول لمنتج محلي؛ strip + ضغط NSIS؛ لا تنزيل عند التثبيت (offline-first installer) |
| R5 | تشتت النطاق (هيكلة + منتج + تحديثات معاً) | عالي/عالي | ترتيب M0→M3 صارم؛ كل نقل commit مستقل؛ لا ميزات في M1 |
| R6 | فقدان كلمة مرور تشفير النسخ | منخفض/عالي | تحذير صريح عند التفعيل + اختبار استعادة إلزامي بعد التفعيل مباشرة |
| R7 | SmartScreen/مضاد فيروسات يحجب غير الموقّع | مؤكد قبل التوقيع/متوسط | توقيع في M3؛ توزيع داخلي موثق (D1) يخفف الاحتكاك قبلها |
| R8 | انحراف دلالات أثناء النقل الميكانيكي | منخفض/عالي | اختبارات 28+22+17 حاجز قبل/بعد كل نقل؛ مراجعة diff بلا تغيير منطق |
| R9 | pg_dump/psql بإصدار مختلف عن PG المضمّن | منخفض/عالي | تُدفن الحزمة كلها من مصدر إصدار واحد؛ فحص تطابق إصدار عند إقلاع الخدمة |
| R10 | ترحيل forward-only يفشل بعد التحديث | منخفض/عالي | نسخة pg_dump إلزامية قبل الترحيل + rollback للـ binary + رسالة "لا تراجع" واضحة |

---

## 10. خارج النطاق — ما لن نفعله (حماية التركيز)

- offline mode / طوابير محلية / مزامنة (خارج خط الأساس صراحةً — انقطاع LAN يوقف العمليات الخادمية).
- multi-branch / multi-tenancy / ولاء / وصفات وتكلفة طعام / تكاملات خارجية / محاسبة متعددة العملات (spec 24 + D1).
- Customer Display: **معلّق على قرار ربط** (D-21 — كيف ترتبط الشاشة بطلب؟) — لا يُبنى قبل قرار المالك.
- PITR تشغيلي كامل: يصبح *قابلاً* للتفعيل مع PG المضمّن، لكن تفعيله + RPO/RTO نهائي = قرار لاحق بعد بيانات حقيقية.
- لوحة مراقبة رسومية مخصصة (CPU/RAM/LAN) — بطاقة الصحة المبسطة (§7.5) تكفي المنتج الداخلي.
- أي تسويق/تراخيص/فوترة — D1 ثابت.

---

## 11. الملاحق

### الملحق A — مسودة ADR: التثبيت المتكامل (يُحفظ بالرقم التالي في docs/adr/)

```markdown
# ADR-00X: All-in-One Installer (وضع النشر الافتراضي)

## الحالة
مقترح — يتطلب اعتماد المالك (P1 + P2).

## السياق
OPERATIONS §9.4 يشترط قرار منتج موثقاً للتثبيت المتكامل. الهدف: تثبيت بنقرتين لغير التقني
(§0 من IMPROVEMENT-PLAN). الوضع الحالي (خادم منفصل + PG يدوي) يبقى مدعوماً كوضع متقدم.

## القرار
1. مثبّت Windows واحد (NSIS عبر Tauri) يضم: PG17 binaries + ros-server كخدمة + print-agent
   كخدمة + تطبيقات POS/Admin/KDS + WebView2 offline.
2. البيانات في %ProgramData%\RestaurantOS\data؛ منفذ قاعدة عشوائي loopback-only؛
   synchronous_commit=on؛ JWT secret مولّد تلقائياً بملف ACL-mحمي.
3. TLS: CA محلية + شهادة خادم تُولَّد عند التثبيت (rcgen) وتُضاف لمخزن الثقة؛
   يبقى فشل-مغلق production بلا TLS.
4. المعالج (/setup) هو المسار الوحيد لإنشاء المالك في هذا الوضع (D-18/D-24)؛
   تُحذف كلمة المرور الافتراضية من الوثائق.
5. اكتشاف الخادم mDNS؛ إقران الأجهزة بزر اعتماد واحد من Admin (نفس البوابة الأمنية).
6. تحديث: التطبيقات عبر tauri-plugin-updater موقّع؛ الخادم عبر استبدال binary موقّع
   مع pg_dump إلزامي قبل الترحيل وrollback عند فشل الإقلاع.
7. إلغاء التثبيت يحتفظ بالبيانات افتراضياً مع خيار حذف صريح.

## العواقب
+ يحقق الهدف القابل للقياس؛ يزيل Docker/.env/cargo/npm من جهاز المطعم.
+ pg_dump/psql مضمّنان بإصدار مطابق → النسخ والتدريب يعملان على جهاز نظيف.
− حجم المثبّت ~100–150MB؛ صلاحية admin مرة واحدة عند التثبيت.
− يتطلب اختبار ترقية NSIS (sidecar) وصيانة حزمة PG عند ترقيات PG الرئيسية.
− وضع B (خادم منفصل) يبقى مساراً موازناً يجب ألا ينكسر (اختبارات CI الحالية تغطيه).

## البدائل المرفوضة
SQLite (تخسر NUMERIC/locks/drill) · Docker Desktop كمتطلب (غير تقني لن يثبته) ·
HTTP بلا TLS على LAN (مرفوض أمنياً — P2).
```

### الملحق B — مقتطف tauri.conf.json (تطبيق Admin كمضيف للمثبّت — توضيحي)

```jsonc
{
  "bundle": {
    "resources": [
      "../../installer/pg/**/*",
      "../../installer/bin/ros-server.exe",
      "../../installer/bin/ros-print-agent.exe",
      "../../installer/webview2/MicrosoftEdgeWebview2Setup.exe"
    ],
    "windows": {
      "nsis": {
        "installerHooks": "../../installer/hooks.nsh",
        "languages": ["Arabic", "English"],
        "displayLanguageSelector": true
      }
    }
  },
  "plugins": {
    "updater": {
      "pubkey": "<MINISIGN_PUBLIC_KEY>",
      "endpoints": [
        "https://github.com/Uploading-00/Restaurant-OS-new/releases/latest/download/latest.json"
      ]
    }
  }
}
```

> `hooks.nsh` مسؤول عن: تسجيل الخدمات · قاعدة Firewall · initdb · توليد/تثبيت CA ·
> استبدال الـ sidecar صراحةً عند الترقية (R2) · خيار الاحتفاظ بالبيانات عند الإلغاء.

### الملحق C — هيكل workflow الإصدار (GitHub Actions — مختصر)

```yaml
name: release
on:
  push:
    tags: ["v*"]
permissions: { contents: write }
jobs:
  windows:
    runs-on: windows-latest
    steps:
      - uses: actions/checkout@<SHA>
      - uses: actions/setup-node@<SHA>
        with: { node-version: 22 }
      - uses: dtolnay/rust-toolchain@stable
      - run: npm ci && npm run typecheck && npm test
      - run: cargo test --manifest-path server/Cargo.toml   # + integration مع PG خدمة
      - run: scripts/package.sh suite                        # المثبّت المتكامل
      - name: Sign (Authenticode / Trusted Signing)
        run: <sign-command> dist-packages/windows/*.exe
      - name: Updater manifest (minisign)
        run: <generate latest.json + .sig>
      - name: SBOM + SHA-256
        run: cargo cyclonedx && sha256sum dist-packages/windows/* > SHA256SUMS.txt
      - uses: softprops/action-gh-release@<SHA>
        with:
          files: |
            dist-packages/windows/*
            latest.json
            SHA256SUMS.txt
```

### الملحق D — إضافات إلزامية إلى RELEASE.md §4 (قائمة QA)

11. جهاز Windows نظيف: تثبيت المثبّت المتكامل ← إعادة تشغيل ← بيع نقدي حتى الإيصال (صفر طرفية).
12. قطع الكهرباء أثناء البيع ← إعادة التشغيل: لا فقدان بيانات.
13. ترقية فوق تثبيت قائم: البيانات سليمة + الـ sidecar استُبدل فعلاً (فخ NSIS Known-issue).
14. محطة ثانية: mDNS + إقران بزر + بيع.
15. استعادة موجّهة من الواجهة + نسخة أمان للحالية قبل التبديل.
16. إلغاء تثبيت (الاحتفاظ بالبيانات) ← إعادة تثبيت ← البيانات تعود.
17. تحديث تلقائي موقّع للتطبيقات + تحديث خادم مع rollback مُختبَر.
18. تشفير نسخ USB (إن فُعّل) + استعادة ناجحة منه بكلمة المرور.

### الملحق E — مؤشرات النجاح (KPIs)

| المؤشر | الهدف |
|---|---|
| زمن التثبيت حتى أول بيع (جهاز نظيف) | ≤ 10 دقائق |
| قرارات بشرية أثناء التثبيت | ≤ 3 (+ نقرة UAC واحدة) |
| أوامر طرفية في سيناريو المستخدم الكامل | **0** |
| نجاح تدريب الاستعادة الأسبوعي | 100% (أي فشل = إنذار أحمر) |
| نجاح الترقية فوق تثبيت (بيانات سليمة) | 100% في QA |
| زمن استعادة موجّهة من الواجهة | ≤ 5 دقائق لأرشيف نموذجي |
| تحذيرات clippy / ثغرات High+ غير مستثناة | 0 / 0 |

### الملحق F — مراجع خارجية

[1] postgresql_embedded (theseus-rs) — تثبيت/تشغيل PostgreSQL مضمّن مع التطبيق على Windows/macOS/Linux:
    https://github.com/theseus-rs/postgresql-embedded · https://docs.rs/postgresql_embedded
[2] Tauri 2 — Embedding External Binaries (sidecar) وresources:
    https://v2.tauri.app/develop/sidecar/
[3] Tauri 2 — Windows Installer (NSIS/WiX):
    https://v2.tauri.app/distribute/windows-installer/
[4] Tauri v2 updater — latest.json على GitHub Releases:
    https://v2.tauri.app/plugin/updater/
[5] توقيع التحديثات إلزامي (minisign) — نفس مرجع [4].
[6] عيب معروف: NSIS sidecar لا يُستبدل عند إعادة التثبيت/الترقية (Tauri v2):
    https://github.com/tauri-apps/tauri/issues/15134

---

## سجل تغيير هذه الوثيقة

| التاريخ | التغيير |
|---|---|
| 2026-12-07 | **v1.3** — إضافة §8.3: الخطة التنفيذية الشاملة إلى v1.5.0 (Sprint 0 · المسارات 1–4 · الجدول الزمني · KPIs) · تحديث الحالة: الخطوة 1.1 منجزة مبكراً — أول Setup.exe غير موقّع أخضر (تشغيل 47838360804 على `c367148`) · ثم **اعتمد المالك Sprint 0 كاملاً في نفس اليوم** (P3–P6 + P10–P14 في DECISIONS.md) وافتُتح `feat/c2-discovery` في worktree منفصل |
| 2026-12-07 | تدقيق خارجي وُجِّه إلينا كشف تسرباً توثيقياً — صُحح هنا وفي README/REMAINING-WORK/STATUS: أرقام §0/§1.1 (44 وحدة يدوية +134 مولّدة + 29 تكامل)، G3 الاستعادة الموجّهة **منفذة** لا «ينقصها الزر»، ترحيلات 0001–0019. الأرقام دُققَت من الكود: 62 تصريح `test(` + اختبا setup/seed = 64 E2E |
| 2026-12-06 | **v1.2** — اعتماد المالك P1+P2+P7–P9 (قرارات جديدة: استرجاع قفل الأجهزة، الترخيص، تشفير النسخ) · تحديث أرقام التحقق (176/26/6/1/14/64) · تصحيح ادعاء وضع Docker · إضافة §8.2 بتفصيل المحطات A/B/C1–C4 ونتائج التدقيق المنتجي |
| 2026-12-04 | إنشاء الوثيقة (v1.0) — مسودة للاعتماد P1–P6 |