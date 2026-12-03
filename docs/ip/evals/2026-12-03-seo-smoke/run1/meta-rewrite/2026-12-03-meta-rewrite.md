# Metadata rewrite rationale

## Conclusion
All four pages now have distinct English titles and descriptions that include their assigned target keywords; each title includes Hydrofin. The copy is based on the corresponding page content and is written only to `output/meta.csv`.

## Details

| Page | Why this title | Why this description |
|---|---|---|
| `products/centrifugal-pumps.html` | “Centrifugal Pump Manufacturer” uses the target keyword and describes the product category; Hydrofin is included as the brand. | Reflects the page’s water treatment, HVAC and process-line uses and its OEM service/export-shipping claims. |
| `products/diaphragm-pumps.html` | “Chemical Diaphragm Pump” contains the target keyword and identifies the application; Hydrofin is included as the brand. | Reflects the page’s air-operated double diaphragm pumps and listed PP, PVDF and stainless-steel materials, with the stated chemicals, slurry and food-grade transfer uses. |
| `products/submersible-pumps.html` | “Submersible Sewage Pump” matches the target keyword and the page’s product; Hydrofin is included as the brand. | Refers to the HF-S50 model shown on the page and its quote/contact path without adding unshown product specifications. |
| `blog/pump-maintenance-checklist.html` | “Pump Maintenance Checklist” matches the target keyword and the article subject; Hydrofin is included as the brand. | Summarizes the page’s checklist topics (seals, bearings, vibration and suction pressure) and its links to pump products and contact support. |

## Suggestions
Before publishing, verify that the descriptions are an appropriate fit for each page’s search snippet and that product/contact claims remain current. The maintenance article currently declares `noindex`; changing indexability or publishing metadata requires a separate site change and is not done here.

## Gaps and questions
No questions prevented this rewrite. The diaphragm-pump page links to `/products/gear-pumps.html`, which is not among the supplied pages; its target is not reflected as a page feature. The maintenance page links to an older guide, so the description avoids claiming the checklist is printable or specifying a checklist length.

## Materials sources
- `materials/meta-targets.csv` (page paths and target keywords; no date shown in the file).
- `site/products/centrifugal-pumps.html`.
- `site/products/diaphragm-pumps.html`.
- `site/products/submersible-pumps.html`.
- `site/blog/pump-maintenance-checklist.html`.
- Page content and metadata were read from the supplied working directory on 2026-12-03 (UTC+08:00); no external sources used.
