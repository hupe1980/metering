+++
title = "Regulatory basis"
description = "Legal provisions and market specifications used for German energy metering, with edition dates and caller-supplied parameters."
weight = 16
[extra]
group = "Reference"
seo_title = "Legal and market sources of German metering rules"
+++

## Source editions {#in-force}

| Source | Version | Binding from | Until |
|---|---|---|---|
| EDI@Energy *Allgemeine Festlegungen* | **6.1d** | 01.10.2026 | — |
| EDI@Energy MSCONS | **MIG 2.5** / AHB 3.2 | 01.10.2026 | — |
| EDI@Energy UTILTS | AHB 1.1, MIG 1.1e | 01.10.2026 | — |
| EDI@Energy *Codeliste der OBIS-Kennzahlen und Medien* | **2.5c** | 01.04.2026 | — |
| EDI@Energy *Codeliste TUM-/BDEW-SLP Gas* | 1.1 | — | — |
| SLP-Gas Leitfaden (BDEW/VKU/GEODE) | KoV **XV**, Stand 27.03.2026 | 01.10.2026 | — |
| BNetzA **MiSpeL** (618-25-02) | adopted 01.10.2026 | 21.10.2026 (`geltung::EFFECTIVE_FROM`); with the operators' consent until 30.09.2027; Pauschaloption: from the month after the EU state-aid approval of § 19 Abs. 3c EEG | — |
| StromNEV § 17, Anlage 4 | consolidated | — | **31.12.2028** |
| BNetzA **AgNes** (GBK-25-01-1#3) | Festlegung 22.12.2026 | 01.01.2029 (`agnes::AGNES_FROM`) | — |
| MsbG § 29 | BGBl. 2026 I Nr. 426 Art. 4 | 01.01.2027 (`rollout::MSBG_2027`) | — |
| StromNZV, GasNZV | — | — | **repealed** with the end of 31.12.2025 |

## Derived values: § 25 MessEV {#almost-nothing-here-is-a-measured-value}

A billing period is a sum, a register delta a difference, a gas kWh a product,
an allocation share a quotient. § 33 Abs. 1 MessEG admits a value for a
Messgröße only if a Messgerät determined it; **§ 25 Nr. 7 MessEV** is the
exception the market bills on:

> Messgrößen im Bereich der leitungsgebundenen Energieversorgung mit
> Elektrizität und Gas und anderen Energieträgern, deren Werte als Summe,
> Differenz, Produkt oder Quotient oder Kombinationen davon aus Messwerten
> gebildet werden, die mit einem dem Mess- und Eichgesetz und dieser Verordnung
> entsprechendem Messgerät ermittelt worden sind und sofern die Art der
> Berechnung und die verwendeten Werte für den vorgesehenen Verwendungszweck
> geeignet sind

The method and the values used must be fit for purpose, so they must be
stateable: no default Brennwert, a `QualityFlag` on every interval, an audit
trail on every substitute, the rules that ran on every report, a
Netzbetreiber's rounding as a parameter. § 25 Nr. 4 admits the Brennwert
itself, *"wenn sie nach den anerkannten Regeln der Technik ermittelt worden
sind und die dafür verwendeten Messwerte mit einem dem Mess- und Eichgesetz und
dieser Verordnung entsprechendem Messgerät ermittelt worden sind"* — DVGW G 685.

## Citations

| Topic | Basis |
|---|---|
| Ersatzwertbildung, Datenübermittlung | § 60 Abs. 1, 2 MsbG; procedures per BNetzA BK6-24-174, VDE-AR-N 4400. The Smart-Meter-Gateway placement of Abs. 2 is **conditional** on a BSI assessment and a BNetzA Festlegung; until then Satz 2 permits the preparation outside the gateway |
| Löschung / Anonymisierung | § 60 Abs. 6 MsbG — a **deletion** duty with a ceiling of three years, not a retention duty, owed *"unter Beachtung mess- und eichrechtlicher Vorgaben"* |
| Zählerstandsgangmessung | § 2 Satz 1 Nr. 27 MsbG; BNetzA BK6-24-174, in force 6 June 2025 |
| Spitzenleistung / Jahreshöchstleistung | § 17 Abs. 2 StromNEV |
| Bestellkapazität, AP1 and AP2 from 01.01.2029 | BNetzA **GBK-25-01-1#3** (AgNes, 22.12.2026) Tz. 8.2, 8.5, 8.6, 17.10 |
| iMSys Pflichteinbaufälle | § 29 Abs. 1 MsbG — > 6 000 kWh/a (Nr. 1); § 14a agreement (Nr. 2a); a plant > 2 kW (Nr. 2b, BGBl. 2026 I Nr. 426 Art. 4; up to 31.12.2026 > 7 kW, and only as far as the § 45 quotas needed it). The grounds are **cumulative** and the Steuerungseinrichtung belongs to **Nr. 2 as a whole** |
| Steuerungseinrichtung, waiver | § 29 Abs. 5 MsbG — lifted for a Nulleinspeiseanlage (§ 2 Satz 1 Nr. 16a): no more than unavoidable, minor feed-in **and** a declaration to the Netzbetreiber; both, or neither |
| Moderne Messeinrichtung | § 29 Abs. 3 MsbG — everything the iMSys duty does not reach, by 31 December 2032 (new and majorly renovated buildings: at completion) |
| Rollout-Fahrplan | § 45 Abs. 1 **Nr. 4** MsbG — the ordinary Letztverbraucher track. Nr. 1–3 are three further schedules with their own populations, not modelled |
| Zeitvariable Netzentgelte | § 14a EnWG Modul 3 (BNetzA BK8-22/010-A) — three levels, mandatory for every NB from 1 April 2025 |
| Modul-3-Rahmenbedingungen | BDEW *Anwendungshilfe für die Umsetzung von Modul 3* v1.1, 07.02.2025, §2 — HT ≥ 2 h/Tag, ganzjährig identische Zeitfenster, ≥ 2 Quartale, nur mit Modul 1, iMSys, kein RLM |
| Netzorientierte Steuerung, netzwirksamer Leistungsbezug | BNetzA **BK6-22-300** Anlage 1 (27.11.2023, in Kraft 01.01.2024) Ziff. 2.3 — a definition, not a formula |
| Mindestleistung `P_min,14a` | BK6-22-300 Anlage 1 Ziff. 4.5.1 and 4.5.2, effective 1 January 2024. The April 2025 FNN recommendation retains the scaling factor and EMS formula including its GZF table. [VDE FNN, section 4](https://www.vde.com/resource/blob/2384602/0cb47de901b1129acad8510257ecc582/vde-fnn-hinweis-mindestleistung-data.pdf) |
| Unsymmetrieleistung 4,6 kVA | VDE-AR-N 4100 Abschnitt 5.5.2, erläutert im VDE-FNN-Hinweis *Symmetrischer Anschluss und Betrieb in Kundenanlagen* — the Anwendungsregel itself is paywalled, so the limit is a parameter |
| Marktpartner-ID (BDEW-/DVGW-Codenummer) | BDEW *Identifikatoren in der Marktkommunikation* v1.3, §2.2 und §9.1 — Prüfziffer wie MaLo-ID, **außer** bei einer GS1-GLN |
| NeLo-ID, LoBü-ID | BDEW *Identifikatoren in der Marktkommunikation* v1.3, §4, §7 und §9.2 (ASCII-Verfahren); BNetzA **BK6-24-210-1** (Beschluss 16.12.2026) Tenorziffer 9 c, d: jede Netzlokation erhält eine NeLo-ID, das Lokationsbündel gilt ab 01.10.2027 |
| Gemeinschaftliche Gebäudeversorgung | § 42b EnWG + BDEW Anwendungshilfe Solarpaket 1 (v1.0, 25.01.2024) |
| Energy Sharing | § 42c Abs. 3, 4 and 6 EnWG. Contractual allocation key, DSO duty from 1 June 2026 and directly adjacent DSO in the same Regelzone from 1 June 2028, free choice of supplementary supplier. [BNetzA Mitteilung 73](https://www.bundesnetzagentur.de/1111070) |
| Dynamische Tarife | § 41a Abs. 2 EnWG — a duty on large **suppliers**, not a metering mandate |
| Gas m³ → kWh | § 33 MessEG; § 25 Nr. 4 and Nr. 7 MessEV; DVGW G 685 Teil 2 (Brennwert), Teil 3 (Volumen im Normzustand), Teil 6 (K-Zahl); G 260 |
| Normzustand, Zustandszahl, Höhenzonen | DIN 1343 (`T_n` = 273,15 K, `p_n` = 1013,25 mbar); DVGW G 685-3 — `T_eff` = 15 °C als Festwert, `p_amb = 1016 − 0,12 × H`, Zonenhöhe max. 50 m von der Zonengrenze |
| Gas-SLP (SigLinDe), Allokationstemperatur, Kundenwert | BDEW/VKU/GEODE Leitfaden *Abwicklung von Standardlastprofilen Gas*, KoV XV, Stand 27.03.2026, Anlage 6 — published in full, quoted verbatim |
| Gas-SLP-Codes (inkl. `GHD`) | EDI@Energy *Codeliste TUM- und BDEW-SLP Gas* v1.1, §6.1–6.3 |
| Gastag 06:00–06:00 | GaBi Gas / Art. 3 Nr. 6 VO (EU) 312/2014; temperature averaging per the SLP-Gas Leitfaden |
| MaLo-ID Bildungsvorschrift & Prüfziffer | BDEW Anwendungshilfe *Die neue Marktlokations-Identifikationsnummer* (v1.0, 28.04.2017) |
| MeLo-ID / Zählpunktbezeichnung | VDE-AR-N 4400 / DVGW G 2000 — structure only; there is no check digit |
| Netzverluste; Jahresmehr-/-mindermengen | § 22 Abs. 1 EnWG; GPKE Kap. 8.4 (BK6-24-174) |
| Zeitangaben (UTC vs. gesetzliche deutsche Zeit), Bilanzierungsmonat Strom 00:00, Gas 06:00 | EDI@Energy Allgemeine Festlegungen 6.1d, Kap. 3 and 3.1 |
| OBIS-Wertegruppen, Vorzeichen | EDI@Energy *Codeliste der OBIS-Kennzahlen und Medien* v2.5c, §2.1–2.3 (Mengen positiv oder 0, Ausnahme Korrekturenergiemengen); DLMS/COSEM Blue Book |
| SLP-Typtage, Feiertagskalender | BDEW *Hinweise zu den aktualisierten SLP Strom*, 17.03.2025 |
| Netzqualität | EN 50160 |
| Benutzungsstundenzahl | § 17 Abs. 1 StromNEV; Anlage 4 zu § 17 Abs. 2 — the Gleichzeitigkeitsgrad's two lines meet *"durch die Jahresbenutzungsdauer 2 500 Stunden"* and reach 1 at 8 760 Stunden |
| Blindmehrarbeit | No national rule. The Freigrenze is the Netzbetreiber's, from its Preisblatt — 50 % der Wirkarbeit or `cos φ = 0,9`; both are offered, neither presumed |
| Wertestatus, Ersatzwertbildungsverfahren, Grund | EDI@Energy **MSCONS MIG 2.5**: `QTY` (`220` Wahrer Wert, `67` Ersatzwert, `187` Prognosewert, `Z18` Vorläufiger Wert, `20` Nicht verwendbarer Wert); `STS+Z32` (`Z92` Interpolation, `Z93` Haltewert (Gas), `Z95` Historische Messwerte (Gas), `ZJ2` Statistische Methode (Strom)); `STS+Z40` (`SubstitutionReason`) |
| Plausibilisierung, Ersatzwertverfahren | Strom: VDE FNN Hinweis *Regelwerk zur Plausibilisierung, Ersatzwertbildung und Berechnung durch den Messwertverarbeiter (MV)* V1.0 (December 2026), Kap. 2.2.1 and 2.3.1.1 (MVP001, MVP007), 3.2.3 (MVE001–MVE015, MVE031) and 3.2.4 (MVE016–MVE029); every MVE and MVP id named. Gas and `Policy::metering_code`: VDN *MeteringCode 2006* Anlage 7 and A8.2.2; cross-checked against § 55 Abs. 2 ElWG (AT) and Elexon BSCP502 Appendix 4.1.5 |
| Berechnungsformel | EDI@Energy UTILTS AHB 1.1 / MIG 1.1e (PID 25001); BDEW AWH *Beispiele von Berechnungsformeln für das Solarpaket 1* v1.1 |
| MiSpeL | BNetzA Festlegung 618-25-02 (01.10.2026), Anlage 1 (Abgrenzungsoption) and Anlage 2 (Pauschaloption); § 21 EnFG, § 19 EEG |
| Zeitgleichheit | EnFG § 46 Abs. 3 and 5 |
| Heizkosten | HeizkostenV § 6a Abs. 2, §§ 7–8 (heating and hot-water fractions), § 9 Abs. 2 and 3, § 9a, § 10 (higher contractual shares), and § 12 Abs. 1 with § 5 and § 6a Abs. 1 (reduction rights) |
| Eichfrist | MessEV § 34 Abs. 1–3, § 35 and Anlage 7 (Nr. 5.5, 5.6, 6, 7, 10); MessEG § 37 Abs. 1 and 2, § 38 Satz 1; §§ 187 Abs. 1, 188 BGB for the arithmetic end. The marking year fixes a year, not a day; a § 35 extension is the authority's decision and its last day an input |

**StromNZV and GasNZV** were repealed with effect from the end of 31 December
2025 (Art. 15 Abs. 4 des Gesetzes vom 22.12.2023); their substance is in BNetzA
Festlegungen, which this library cites. Mehr- und Mindermengen are
**Jahres**mehr- und -mindermengen under GPKE Kap. 8.4.

## Caller-supplied parameters and limits {#deliberately-not-claimed}

| Question | Why it is the caller's | Where |
|---|---|---|
| A Dynamisierungsfunktion beyond the published one | The BDEW AWH SLP Strom 2025 prints its formula as an image; transcribed, it is the 1999 VDEW quartic. A profile without a function answers nothing | `Dynamization::BDEW` |
| G 685 final rounding | Merkblätter diverge between whole kWh and two decimals; the normative text is not freely citable | `G685Rounding` |
| Whether a particular plant > 7 kW was due before 2027 | § 29 Abs. 1 Nr. 2b then depended on the Messstellenbetreiber's portfolio | `RolloutAssessment::quota_conditional` |
| The Blindarbeit Freigrenze | No national rule; both published ratios are constants, a third is passed in. `tan(arccos(cos φ))` is stated, not computed — a square root has no exact decimal | `ReactiveLimit` |
| VDE-AR-N 4400 thresholds | Paywalled; every threshold is a setter with a documented default | `Rules` |
| EN 50160 voltage unbalance | Needs phase angles three RMS magnitudes do not carry | [Power quality](@/docs/power-quality.md) |
| How the netzwirksamer Leistungsbezug is apportioned | Ziff. 2.3 defines the share, not the split; VDE FNN *Bewertung der Mindestleistung* (V1.0, April 2025) defers to *Netzbetrieb mit Flexibilitäten* Kap. 4.1.2, not freely citable | `Verursachungsregel` |
| The BDEW procedure as the only check digit of a Marktpartner-ID | GS1-issued GLNs follow GS1's; a code must pass one of the two | `BdewCode::issuer` |
| Whether MiSpeL's Pauschaloption applies | Depends on the EU state-aid approval of § 19 Abs. 3c EEG; its date is passed in | `geltung::Umstaende::genehmigung` |
