# فهرس وثائق المشروع — Restaurant OS

> ابدأ من هنا. آخر تحديث: **2026-12-07**

## خريطة القراءة حسب دورك

| أنت… | ابدأ من | ثم |
|---|---|---|
| مالك المشروع / متخذ القرار | [SPECIFICATION.md](SPECIFICATION.md) — ما اتفقنا عليه | [STATUS.md](STATUS.md) ما نُفّذ، ثم [REMAINING-WORK.md](REMAINING-WORK.md) لاعتماد القرارات المعلّقة |
| مطوّر جديد على المشروع | [SPECIFICATION.md](SPECIFICATION.md) + [ARCHITECTURE.md](ARCHITECTURE.md) | [API.md](API.md) و[WEBSOCKET.md](WEBSOCKET.md)، ثم مهارات `.github/skills/` قبل أي تغيير |
| مدير نظام / مشغّل | [OPERATIONS.md](OPERATIONS.md) | [README](../README.md#quick-start) للتثبيت السريع |
| ضابط جودة / مراجع | [TESTING.md](TESTING.md) | [DECISIONS.md](DECISIONS.md) للبدائل المنفذة |
| متتبّع للتقدم | [CHANGELOG.md](CHANGELOG.md) | [STATUS.md](STATUS.md) و[REMAINING-WORK.md](REMAINING-WORK.md) |

## الوثائق الكاملة

### الخط الأساس والنطاق
- [SPECIFICATION.md](SPECIFICATION.md) — **المستند المرجعي الأول**: مواصفة التطوير الرئيسية v1.0 (خط الأساس المعتمد) منظمة، والمصدر الحرفي في [`.github/skills/`](../.github/skills/README.md).

### حالة العمل
- [MASTER-PLAN.md](MASTER-PLAN.md) — **الخارطة الحية الموحَّدة**: من الحالة الراهنة إلى v1.5.0 ثم v1.7.0 (المسار الحرج C2→C3→C4→QA→التوقيع، المسار الموازي، المخاطر، KPIs) — كل قراراتها موقّعة.
- [STATUS.md](STATUS.md) — ما نُفّذ فعلاً (المراحل 1–9 + دفتر الأستاذ + إعادة التصميم) بمصفوفة تتبع وأدلة.
- [REMAINING-WORK.md](REMAINING-WORK.md) — ما تبقّى: تغليف منصات المرحلة 10 وPITR التشغيلي، القرارات المعلّقة، فجوات المواصفة.
- [CHANGELOG.md](CHANGELOG.md) — سجل الإصدارات.
- [DECISIONS.md](DECISIONS.md) — قرارات سير العمل D-1…D-27 (**D-1…D-19 معتمدة نهائياً** بموجب P6) + سياسات W4 الموقعة **D-28…D-32** + قرارات المنتج P-series: **كلها معتمدة** (P1+P2+P7–P9 في 2026-12-06، P3–P6 + P10–P14 ≡ D-28…D-32 في 2026-12-07).
- [IMPROVEMENT-PLAN.md](IMPROVEMENT-PLAN.md) — خطة التحسين والجاهزية المنتجية v1.3 (M0–M3، المثبّت المتكامل؛ §8.3 اللقطة الأصلية للخطة — الخارطة الحية في MASTER-PLAN.md).

### الهندسة والتشغيل
- [ARCHITECTURE.md](ARCHITECTURE.md) — النظام والوحدات والحدود.
- [API.md](API.md) — نقاط REST، المغلّف، تدفق المصادقة.
- [WEBSOCKET.md](WEBSOCKET.md) — الأحداث، المغلّف، قواعد إعادة الاتصال.
- [ERD.md](ERD.md) — مخطط قاعدة البيانات.
- [OPERATIONS.md](OPERATIONS.md) — دليل التشغيل والعمليات والاستعادة وتدريبات الاستعادة.
- [RELEASE.md](RELEASE.md) — تغليف المرحلة 10: مصفوفة البناء لكل منصة، الأيقونات، التوقيع، وقائمة QA قبل الإطلاق.
- [UI-DESIGN.md](UI-DESIGN.md) — نظام تصميم "Showake" (سمتان، RTL).
- [adr/](adr/) — سجلات القرارات المعمارية ADR-001…008 (ADR-007 مقترح: المثبّت المتكامل · ADR-008: لا حاجة لـ`.sqlx` offline).
- [TESTING.md](TESTING.md) — الاختبارات والتحقق.
- [screenshots/](screenshots/README.md) — لقطات موثقة للتطبيقات الثلاثة والسمتين.

## قواعد ثابتة عند التعديل

1. `.github/skills/` **نص حرفي لا يُعدّل** — هو خط الأساس المعتمد؛ أي بديل هندسي يوثَّق كـ ADR أو قرار D- في DECISIONS.md.
2. كل مرحلة تُغلَّق بتحديث STATUS.md وCHANGELOG.md واختبارات تكامل جديدة.
3. لا ادعاء ميزة في أي وثيقة دون دليل من الكود/الاختبارات (قاعدة خط الأساس).
4. فجوات المواصفة (رأس `14.2 Log`، RPO/RTO…) لا تُستكمل بالافتراض — قرار المالك أولاً (REMAINING-WORK §4).

- [SCOPE-UPDATE-v1.1.md](SCOPE-UPDATE-v1.1.md) — تحديث نطاق المنتج المعتمد: QR Menu + Kiosk + نموذج الطلب الموحد (v1.1)
- [PROPOSALS-W4.md](PROPOSALS-W4.md) — مقترحات سياسات W4 (ولاء/COGS/ضرائب/شاشة عميل) بانتظار قرار المالك
