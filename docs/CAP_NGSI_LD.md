# CAP 1.2 JSON alert profile in SynapseCity SOS

SynapseCity SOS uses the message model of
[OASIS CAP 1.2](https://docs.oasis-open.org/emergency/cap/v1.2/CAP-v1.2-os.html)
and shares alert data through
[ETSI NGSI-LD](https://www.etsi.org/deliver/etsi_gs/CIM/001_099/009/01.09.01_60/gs_CIM009v010901p.pdf).
The project publishes its JSON profile as a schema:

- [CAP alert JSON Schema](https://sos.synapsecity.sbs/v1/public/ngsi-ld/v1/cap-alert.schema.json)
- [SOS JSON-LD context](https://sos.synapsecity.sbs/v1/public/ngsi-ld/v1/sos-context.jsonld)
- [HazardAlert entities](https://sos.synapsecity.sbs/v1/public/ngsi-ld/v1/entities?type=HazardAlert)

## Read a message

The public `HazardAlert` entity keeps its ID and existing attributes.
`EmergencyEvent` and `EmergencyShelter` remain separate entities.
The normalized representation wraps the CAP JSON document in a
`JsonProperty`. With `options=keyValues`, `capAlert` is the document itself.

```json
{
  "type": "JsonProperty",
  "json": {
    "identifier": "test-001",
    "sender": "sos.synapsecity.sbs",
    "sent": "2026-12-08T10:00:00Z",
    "status": "Test",
    "msgType": "Alert",
    "scope": "Public",
    "info": [{
      "language": "vi-VN",
      "category": ["Met"],
      "event": "Bản tin diễn tập",
      "urgency": "Unknown",
      "severity": "Unknown",
      "certainty": "Unknown"
    }]
  }
}
```

CAP fields retain their names and code lists. Repeated elements are arrays
and references are objects with `sender`, `identifier` and `sent`.
The representation uses RFC 3339 timestamps. In CAP `area`, polygons use
latitude,longitude pairs and circles use a latitude,longitude center and
radius in kilometers. The NGSI-LD `location` attribute uses GeoJSON
longitude,latitude order.

## Existing and new observations

The API projects legacy observations as `Draft` with deterministic IDs and
`Unknown` for unverified severity, urgency and certainty. It copies a known
publication time and source URL. Expiry comes from a structured source value
or an explicit forward-warning window at the start of an NCHMF bulletin.
An inferred province list or display point is insufficient to populate
CAP `area`. Use `capAlert.status` and `capAlert.info[].expires` to determine
message status and validity.

Authorized SOS hazard writes and VNDMS batches accept the optional
`cap_alert` object. The service validates the JSON Schema and checks
reference chronology, expiry and area geometry. `Update` and `Cancel`
require references, and the public profile accepts only `scope: Public`.
NGSI-LD preserves the supplied message separately from the operational
hazard record. This public JSON profile describes alert data and its lifecycle
references. XML exchange and XML signatures are outside the profile.
