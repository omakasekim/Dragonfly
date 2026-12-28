# Where the data come from, and what you may do with them

Nothing of these data is in this repository or in a release. `dragonfly sync` and the tools fetch them from their publishers to
your computer, one question at a time. Every result names the documents behind it with address, day, hash and terms.

| Source | What for | How it comes | Terms |
|---|---|---|---|
| [GDELT 2.0](https://www.gdeltproject.org/), events in English (`gdelt`) and translated (`gdelt_translated`) | Tension between countries | `dragonfly sync` | Open for any use, with a citation of the project and a link to it. Its site no longer has a page with terms; this is what it said for years |
| [US Treasury, OFAC](https://ofac.treasury.gov/sanctions-list-service): the SDN list (`ofac_sdn`) and the other lists (`ofac_consolidated`) | Who is on a list | `dragonfly sync` | Work of the United States government, in the public domain (17 U.S.C. 105) |
| [European Union](https://data.europa.eu/data/datasets/consolidated-list-of-persons-groups-and-entities-subject-to-eu-financial-sanctions), financial sanctions (`eu_sanctions`) | Who is on the list | `dragonfly sync` | Reuse is allowed with the source named (Decision 2011/833/EU) |
| [United Kingdom](https://www.gov.uk/government/publications/the-uk-sanctions-list), UK Sanctions List (`uk_sanctions`) | Who is on the list | `dragonfly sync` | [Open Government Licence v3.0](https://www.nationalarchives.gov.uk/doc/open-government-licence/version/3/) |
| [Federal Register](https://www.federalregister.gov/) | Notices of the United States | when a notice is looked up | Public domain; anybody may reproduce it "without restriction" (1 CFR 2.6) |
| [EUR-Lex](https://eur-lex.europa.eu/) | Acts of the European Union | when an act is looked up | Reuse is allowed with the source named (Decision 2011/833/EU) |
| [Eurostat, FIGARO](https://ec.europa.eu/eurostat/web/esa-supply-use-input-tables/information-data) (`figaro`) | Input-output tables of 50 economies | `dragonfly sync` | [CC BY 4.0](https://ec.europa.eu/eurostat/web/main/help/copyright-notice), but the data for countries outside the EU, EFTA and the candidates for the EU are not for commercial use |
| [OECD, Inter-Country Input-Output Tables](https://www.oecd.org/en/data/datasets/inter-country-input-output-tables.html) | The same for more countries, if you want | You download the file yourself, because the page refuses programs, and give it to `dragonfly import icio` | [The OECD's terms](https://www.oecd.org/en/about/terms-conditions.html) |
| [CEPII, BACI](https://www.cepii.fr/CEPII/en/bdd_modele/bdd_modele_item.asp?id=37) (`baci`) | Who sold which goods to whom in a year, and the names of goods | `dragonfly sync` | Etalab Open Licence 2.0 |
| [CEPII, ProTEE](https://www.cepii.fr/CEPII/en/bdd_modele/bdd_modele_item.asp?id=35) (`protee`) | How strongly trade reacts to duties | `dragonfly sync` | Etalab Open Licence 2.0 |
| [European Central Bank](https://www.ecb.europa.eu/stats/policy_and_exchange_rates/euro_reference_exchange_rates/html/index.en.html), reference rates (`ecb`) | Dollars and euros | `dragonfly sync`; monthly means when trade is looked up | [Free to use](https://www.ecb.europa.eu/stats/ecb_statistics/governance_and_quality_framework/html/usage_policy.en.html) if the source is named and changes are stated |
| [World Bank, Pink Sheet](https://www.worldbank.org/en/research/commodity-markets) (`world_bank_prices`) | Prices of raw materials, beside the model | `dragonfly sync` | CC BY 4.0 with [additional terms](https://www.worldbank.org/ext/en/legal/terms-conditions/datasets) |
| [UN Comtrade](https://comtradeplus.un.org/), public preview | What every country reports of its trade, by month | when trade is looked up | "UN Comtrade data are provided for internal use only and may not be re-disseminated in any form without UNSD's permission." A limited amount in a few tables or graphs may be published ([policy](https://uncomtrade.org/docs/policy-on-comtrade-data-use/)) |
| [Eurostat, Comext](https://ec.europa.eu/eurostat/web/international-trade-in-goods) | What the members of the EU report, by month | when trade is looked up | CC BY 4.0 |
| [Global Trade Alert](https://www.globaltradealert.org/data-center) | Nothing is taken from it: you get a link | not at all | Its data need an account, and their licence forbids commercial use |
| Your own series | Prices of your own beside the model | `dragonfly import series` | For you to know |

## What this means for you

- **A brief or a report may be passed on**, as we read the terms: it holds results and small tables, and names its sources at the
  end. Leave them there.
- **Do not pass on the data folder.** It holds the answers of UN Comtrade, and those are for you.
- **If you earn money with it**, look at the terms of FIGARO first, or use the tables of the OECD.
- The licence of Dragonfly is about the program. It gives you no right to any of these data.

## What is in the repository

The crosswalks in [data/crosswalks](../data/crosswalks/README.md) hold codes: of countries, of goods, and which industry makes which
goods. Those about goods are derived from files of Eurostat under CC BY 4.0. Everything in [data/fixtures](../data/fixtures/README.md)
is made up.

The program itself holds six numbers of somebody else: the consumer prices of the United States in 2017 to 2022, with which the
[documented case](roundabout.md) counts older dollars as the paper does. They are from the
[Bureau of Labor Statistics](https://www.bls.gov/cpi/) (CUUR0000SA0) and in the public domain.
