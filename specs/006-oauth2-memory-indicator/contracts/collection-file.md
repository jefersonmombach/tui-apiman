# Contract: OAuth 2.0 in the Collection Files

**Plan**: [../plan.md](../plan.md) | **Data model**: [../data-model.md](../data-model.md)

## Position

| File | Path of the section |
|------|---------------------|
| Request | `http.auth`, or the section of a different protocol |
| `folder.yml` | `request.auth` |
| `opencollection.yml` | `request.auth` |

The text `inherit` at this path selects the configuration of the nearest parent. An absent section sends no credentials.

## Example

```yaml
auth:
  type: oauth2
  flow: authorization_code
  authorizationUrl: "{{idp}}/authorize"
  accessTokenUrl: "{{idp}}/token"
  refreshTokenUrl: "{{idp}}/refresh"
  callbackUrl: http://127.0.0.1:8765/callback
  credentials:
    clientId: "{{client_id}}"
    clientSecret: "{{client_secret}}"
    placement: basic_auth_header
  scope: read write
  state: fixed-value
  pkce:
    disabled: false
    method: S256
  additionalParameters:
    authorizationRequest:
      - name: audience
        value: https://api.example.com
        placement: query
  tokenConfig:
    id: admin
    placement:
      header: Authorization
  settings:
    autoFetchToken: true
    autoRefreshToken: true
```

## Fields of each grant type

| Field | Authorization Code | Client Credentials | Password Credentials |
|-------|--------------------|--------------------|----------------------|
| `authorizationUrl`, `callbackUrl`, `state`, `pkce` | Yes | No | No |
| `additionalParameters.authorizationRequest` | Yes | No | No |
| `resourceOwner` | No | No | Yes |
| All other fields of the example | Yes | Yes | Yes |

The `flow` value of Password Credentials is `resource_owner_password_credentials`.

## Write rules

- The writer uses the key order of `yaml/schema.rs`. The order of parameters in a list stays the same.
- A save changes only the edited values. It writes no default value, except `flow`, because the schema requires it.
- A change of `type` or `flow` removes the fields that the new value does not permit.
- The editor writes `header` or `query` in `tokenConfig.placement`, and never both.
- An extra parameter has no key `disabled`, because the schema does not permit it.
- An unsupported value stays unchanged until the user changes it.

## Token prefix

Only `opencollection.yml` can contain a custom prefix:

```yaml
extensions:
  tui-apiman:
    oauth2:
      tokenPrefixes:
        .: Token
        users: JWT
        users/get.yml: ""
```

| Key or value | Meaning |
|--------------|---------|
| `.` | The configuration of the collection |
| `users` | The configuration in `users/folder.yml` |
| `users/get.yml` | The configuration of one request |
| An empty text | No prefix |
| An absent key | `Bearer` |

- An inherited configuration uses the key of the parent that has the configuration.
- The writer sorts the keys. It removes an entry with the value `Bearer` and each empty map of this application.
- All other keys in `extensions` stay unchanged.
- An incorrect type gives `error.yaml.invalid_field` with the path of the key.
