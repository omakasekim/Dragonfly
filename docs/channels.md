# Which news counts in which channel

GDELT files every event under a code of CAMEO, a scheme from the early 2000s with 20 groups of codes. Dragonfly counts some of
them as tension, in four channels. Here is every base code of the scheme (three digits), its channel, and why. A code of four
digits goes with its base code; the few that do not stand under it.

The words are ours, because the codebook is not free for every use. This page is written by a test from the table that the
program uses (`crates/dragonfly-sense/data/cameo.csv`), so the two cannot drift apart.

Three things decided:

- **A step, and not a mood.** Criticism, accusations and demands go on between many countries every day. They would drown the
  few steps that matter, so they count nowhere.
- **Only what goes against the other side.** Relief from a sanction is news about sanctions, and still no blow.
- **One exception, and it has its price.** CAMEO does not know the word tariff. GDELT files most articles about duties under
  "works together in the economy", where trade deals are too. So 061 and 0311 count in `economic_trade`, and the answer of the
  program says how many of the articles come from there. [The trial](tension-trial/README.md) tells how that was found.

| Channel | Base codes | Details that leave their base code for it |
| --- | --- | --- |
| `kinetic` | 171, 180, 181, 183, 184, 185, 186, 190, 191, 192, 193, 194, 195, 196, 200, 201, 202, 203, 204 | none |
| `military_posture` | 138, 139, 150, 152, 154, 155, 176 | 1246 |
| `diplomatic` | 114, 125, 126, 127, 128, 129, 131, 134, 135, 136, 160, 161, 164, 165, 166, 174 | 1622, 1623 |
| `economic_trade` | 061, 143, 162, 163 | 0311, 1211, 1244, 1311, 1312, 1711 |

103 of the 149 base codes count in no channel.

## 01: something is said in public

| Code | What happens | Channel | Why |
| --- | --- | --- | --- |
| 010 | a statement of no particular kind | none | words, not a step against anybody |
| 011 | no comment is made | none | words, not a step against anybody |
| 012 | things are seen darkly | none | an opinion about the future |
| 013 | things are seen brightly | none | an opinion about the future |
| 014 | a policy is being considered | none | nothing has been done yet; a threat would be under 13 |
| 015 | responsibility is taken | none | words about what has happened already |
| 016 | responsibility is denied | none | words about what has happened already |
| 017 | a symbolic act such as laying a wreath | none | a gesture |
| 018 | sympathy or condolence | none | a friendly gesture |
| 019 | agreement is voiced | none | a friendly statement |

## 02: something is asked for

| Code | What happens | Channel | Why |
| --- | --- | --- | --- |
| 020 | a request of no particular kind | none | asking is not a step against anybody |
| 021 | asks to work together in practice | none | asking for cooperation |
| 022 | asks for diplomatic support | none | asking for cooperation |
| 023 | asks for aid | none | asking for cooperation |
| 024 | asks for political reform | none | an appeal about the inner affairs of a country |
| 025 | asks the other side to give way | none | an appeal; what it is about has a code of its own when it is done |
| 026 | asks others to meet or negotiate | none | asking for cooperation |
| 027 | asks others to settle their quarrel | none | asking for cooperation |
| 028 | asks for a mediator to be accepted | none | asking for cooperation |

## 03: says that it wants to work together

| Code | What happens | Channel | Why |
| --- | --- | --- | --- |
| 030 | a will to work together of no particular kind | none | cooperation |
| 031 | wants to work together in practice | none | cooperation |
| 0311 | wants to work together in the economy | economic_trade | announced duties are filed here: in March and April 2025 in 15 of 100 articles against 4 or 5 in 100 of all; like 061 it can also be good news |
| 032 | wants to give diplomatic support | none | cooperation |
| 033 | wants to give aid | none | cooperation |
| 034 | wants to reform politics | none | about the inner affairs of a country |
| 035 | is ready to give way | none | tension goes down |
| 036 | wants to meet or negotiate | none | cooperation |
| 037 | wants to settle a quarrel | none | cooperation |
| 038 | is ready to accept a mediator | none | cooperation |
| 039 | wants to mediate | none | cooperation |

## 04: the two sides talk

| Code | What happens | Channel | Why |
| --- | --- | --- | --- |
| 040 | talks of no particular kind | none | they talk with each other |
| 041 | talks by telephone | none | they talk with each other |
| 042 | pays a visit | none | they talk with each other |
| 043 | receives a visitor | none | they talk with each other |
| 044 | a meeting at a third place | none | they talk with each other |
| 045 | mediates | none | they talk with each other |
| 046 | negotiates | none | they talk with each other; breaking off talks is 164 |

## 05: diplomatic cooperation

| Code | What happens | Channel | Why |
| --- | --- | --- | --- |
| 050 | diplomatic cooperation of no particular kind | none | cooperation |
| 051 | praises or endorses | none | cooperation |
| 052 | defends with words | none | cooperation |
| 053 | rallies support for the other | none | cooperation |
| 054 | recognises diplomatically | none | cooperation |
| 055 | apologises | none | cooperation |
| 056 | forgives | none | cooperation |
| 057 | signs an agreement | none | cooperation; articles about new duties are found here too, because they name an agreement |

## 06: cooperation in practice

| Code | What happens | Channel | Why |
| --- | --- | --- | --- |
| 060 | practical cooperation of no particular kind | none | cooperation |
| 061 | works together in the economy | economic_trade | the codebook has no code for duties and sends trade relations here, and so does the machine: in March and April 2025 the addresses of 40 in 100 articles with this code spoke of duties, against 4 or 5 in 100 of all; so a spike can be a deal as well as a blow |
| 062 | works together militarily | none | cooperation; joint exercises are here and not in military_posture |
| 063 | works together in matters of law | none | cooperation |
| 064 | shares intelligence | none | cooperation |

## 07: aid is given

| Code | What happens | Channel | Why |
| --- | --- | --- | --- |
| 070 | aid of no particular kind | none | cooperation |
| 071 | gives economic aid | none | cooperation |
| 072 | gives military aid | none | cooperation between these two; it can be a threat to a third country, which is not in the row |
| 073 | gives humanitarian aid | none | cooperation |
| 074 | gives protection or peacekeepers | none | cooperation |
| 075 | grants asylum | none | cooperation with persons |

## 08: one side gives way

| Code | What happens | Channel | Why |
| --- | --- | --- | --- |
| 080 | gives way in no particular matter | none | tension goes down |
| 081 | eases restrictions | none | tension goes down |
| 082 | calms protest | none | tension goes down |
| 083 | accepts demands for reform | none | tension goes down |
| 084 | gives back or releases | none | tension goes down |
| 085 | eases economic sanctions | none | tension goes down; counting it as economic_trade would make a relief look like a blow |
| 086 | lets outsiders in | none | tension goes down |
| 087 | calms the fighting | none | tension goes down |

## 09: something is investigated

| Code | What happens | Channel | Why |
| --- | --- | --- | --- |
| 090 | an investigation of no particular kind | none | an inquiry is no measure yet |
| 091 | investigates crime or corruption | none | an inquiry is no measure yet |
| 092 | investigates abuses of human rights | none | an inquiry is no measure yet |
| 093 | investigates a military action | none | an inquiry is no measure yet |
| 094 | investigates war crimes | none | an inquiry is no measure yet |

## 10: something is demanded

| Code | What happens | Channel | Why |
| --- | --- | --- | --- |
| 100 | a demand of no particular kind | none | rhetoric: nothing is done and nothing is threatened |
| 101 | demands practical cooperation | none | rhetoric: nothing is done and nothing is threatened |
| 102 | demands diplomatic support | none | rhetoric: nothing is done and nothing is threatened |
| 103 | demands aid | none | rhetoric: nothing is done and nothing is threatened |
| 104 | demands political reform | none | rhetoric: nothing is done and nothing is threatened |
| 105 | demands that the other side give way | none | rhetoric: nothing is done and nothing is threatened |
| 106 | demands a meeting or negotiations | none | rhetoric: nothing is done and nothing is threatened |
| 107 | demands that a quarrel be settled | none | rhetoric: nothing is done and nothing is threatened |
| 108 | demands a mediator | none | rhetoric: nothing is done and nothing is threatened |

## 11: disapproval

| Code | What happens | Channel | Why |
| --- | --- | --- | --- |
| 110 | disapproval of no particular kind | none | rhetoric; it goes on between many pairs every day and would drown the steps |
| 111 | criticises or denounces | none | rhetoric; it goes on between many pairs every day and would drown the steps |
| 112 | accuses | none | rhetoric; it goes on between many pairs every day and would drown the steps |
| 113 | calls on others to stand against the other side | none | rhetoric towards third parties |
| 114 | complains officially | diplomatic | a formal protest is an act of diplomacy |
| 115 | goes to court | none | a matter of courts; most are between firms and persons |
| 116 | is found guilty or liable | none | a matter of courts; most are between firms and persons |

## 12: something is refused

| Code | What happens | Channel | Why |
| --- | --- | --- | --- |
| 120 | a refusal of no particular kind | none | it does not say what is refused |
| 121 | refuses practical cooperation | none | it does not say what is refused |
| 1211 | refuses cooperation in the economy | economic_trade | what is refused is trade or business |
| 1212 | refuses military cooperation | none | no force is moved and none is threatened |
| 122 | refuses aid that was asked for | none | not to help is no step against somebody |
| 123 | refuses political reform | none | about the inner affairs of a country |
| 124 | refuses to give way | none | it does not say in what |
| 1244 | refuses to ease economic sanctions | economic_trade | the sanctions go on |
| 1246 | refuses to calm the fighting | military_posture | the forces stay as they are |
| 125 | refuses to meet or negotiate | diplomatic | a step in the relations between states |
| 126 | refuses a mediator | diplomatic | a step in the relations between states |
| 127 | refuses a plan to settle the quarrel | diplomatic | a step in the relations between states |
| 128 | defies norms or treaties | diplomatic | breaking a treaty is a step in the relations between states |
| 129 | vetoes | diplomatic | a formal act in an international body |

## 13: a threat

| Code | What happens | Channel | Why |
| --- | --- | --- | --- |
| 130 | a threat that is not said to be of any kind | none | it does not say with what; putting it into one channel would be a guess |
| 131 | threatens with something short of force | diplomatic | what is left when aid and sanctions have codes of their own |
| 1311 | threatens to cut or stop aid | economic_trade | the means is money |
| 1312 | threatens with sanctions or an embargo | economic_trade | a threat with the instruments of this channel |
| 132 | threatens with administrative restrictions | none | a state towards people in its own country |
| 133 | threatens with protest | none | people towards a government |
| 134 | threatens to stop negotiations | diplomatic | a step in the relations between states |
| 135 | threatens to stop mediating | diplomatic | a step in the relations between states |
| 136 | threatens to end the presence of outsiders | diplomatic | a step in the relations between states |
| 137 | threatens with repression | none | a state towards people in its own country |
| 138 | threatens with military force | military_posture | the threat of force |
| 139 | sets an ultimatum | military_posture | the last threat before a step |

## 14: people protest

| Code | What happens | Channel | Why |
| --- | --- | --- | --- |
| 140 | protest of no particular kind | none | people and not states act |
| 141 | a demonstration | none | people and not states act |
| 142 | a hunger strike | none | people and not states act |
| 143 | people strike or boycott | economic_trade | between two countries it is a boycott of goods or a strike in a foreign firm |
| 1431 | a strike for other leaders | none | a political strike inside a country |
| 1432 | a strike for another policy | none | a political strike inside a country |
| 1433 | a strike for rights | none | a political strike inside a country |
| 1434 | a strike for other institutions | none | a political strike inside a country |
| 144 | protesters block the way | none | people and not states act |
| 145 | a riot | none | people and not states act |

## 15: force is shown

| Code | What happens | Channel | Why |
| --- | --- | --- | --- |
| 150 | a show of force of no particular kind | military_posture | forces are shown and not used |
| 151 | police are put on alert | none | police and not armed forces |
| 152 | the army is put on alert | military_posture | forces are shown and not used |
| 153 | more police are called up | none | police and not armed forces |
| 154 | troops are called up or moved | military_posture | forces are shown and not used |
| 155 | cyber forces are built up | military_posture | forces are shown and not used |

## 16: relations are cut back

| Code | What happens | Channel | Why |
| --- | --- | --- | --- |
| 160 | relations are cut back in no particular way | diplomatic | a step in the relations between states |
| 161 | diplomatic relations are cut back or broken off | diplomatic | a step in the relations between states |
| 162 | aid is cut or stopped | economic_trade | the means is money |
| 1622 | military aid is cut or stopped | diplomatic | an ally turns away; no goods are traded and no force is moved against anybody |
| 1623 | humanitarian aid is cut or stopped | diplomatic | a step in the relations between states; it is no instrument of trade |
| 163 | an embargo or boycott or sanctions are imposed | economic_trade | the instruments of this channel; duties are seldom filed here (see 061) |
| 164 | negotiations are broken off | diplomatic | a step in the relations between states |
| 165 | mediation is broken off | diplomatic | a step in the relations between states |
| 166 | an organisation is expelled or withdraws | diplomatic | a step in the relations between states |

## 17: the state uses coercion

| Code | What happens | Channel | Why |
| --- | --- | --- | --- |
| 170 | coercion of no particular kind | none | it does not say what is done |
| 171 | property is seized or damaged | kinetic | force is used against things |
| 1711 | property is confiscated | economic_trade | taking over foreign firms and assets is an economic instrument; a seized ship is counted here too |
| 172 | administrative restrictions are imposed | none | a state towards people in its own country; the codebook calls them sanctions, but they are not economic ones |
| 173 | people are arrested or charged | none | police and courts; a citizen of another country is enough to make a pair |
| 174 | people are expelled or deported | diplomatic | the codebook means persons of any kind, and the machine files expelled diplomats here as often as under 161; deported migrants are counted too |
| 175 | protest is put down with violence | none | a state towards people in its own country |
| 176 | computers or networks are attacked | military_posture | hostile, but below armed force |

## 18: irregular violence

| Code | What happens | Channel | Why |
| --- | --- | --- | --- |
| 180 | irregular violence of no particular kind | kinetic | force is used |
| 181 | people are kidnapped or a ship or plane is hijacked | kinetic | force is used |
| 182 | people are assaulted | none | mostly crime between persons of two countries |
| 183 | a bomb outside of a battle | kinetic | force is used |
| 184 | people are used as a shield | kinetic | part of an armed conflict |
| 185 | an attempt to assassinate | kinetic | force is used |
| 186 | an assassination | kinetic | force is used |

## 19: military force

| Code | What happens | Channel | Why |
| --- | --- | --- | --- |
| 190 | military force of no particular kind | kinetic | armed conflict; the word fight in another sense gets in here too |
| 191 | a blockade is imposed | kinetic | an act of war; for trade it is as grave as an embargo |
| 192 | territory is occupied | kinetic | armed conflict |
| 193 | fighting with small arms | kinetic | armed conflict |
| 194 | fighting with artillery or tanks | kinetic | armed conflict |
| 195 | an air strike | kinetic | armed conflict |
| 196 | a ceasefire is broken | kinetic | armed conflict |

## 20: mass violence

| Code | What happens | Channel | Why |
| --- | --- | --- | --- |
| 200 | mass violence of no particular kind | kinetic | force is used |
| 201 | mass expulsion of people | kinetic | force is used |
| 202 | mass killing | kinetic | force is used |
| 203 | ethnic cleansing | kinetic | force is used |
| 204 | weapons of mass destruction are used | kinetic | force is used |
