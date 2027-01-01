# Feature Specification: OAuth 2.0 Authorization and Memory Indicator

**Feature Branch**: `006-oauth2-memory-indicator`

**Created**: 2027-01-01

**Status**: Draft

**Input**: User description: "Specify the sixth feature for tui-apiman: OAuth 2.0 authorization and a live memory usage
indicator in the status bar. This feature lets users configure OAuth 2.0 settings, fetch access tokens, and attach those
tokens to requests automatically. It works in the interactive workspace and in the headless automated runner."

## Overview

This feature adds OAuth 2.0 authorization to the interactive workspace and to the headless run command. Users configure
OAuth 2.0 on a request, a folder, or a collection. The application gets an access token and attaches it to each request
that uses the configuration.

The application keeps tokens only in RAM. It masks tokens and secrets on the screen, in logs, and in reports.

The feature also adds a memory indicator to the status bar. It shows the current memory use of the application in
megabytes.

These terms have one meaning in this document:

- **Configuration**: The OAuth 2.0 settings of one request, folder, or collection.
- **Grant type**: The method that gets an access token.
- **Identity provider**: The service that signs in the user and supplies tokens.
- **Authorization address**: The address of the sign-in page of the identity provider.
- **Token address**: The address from which the application requests tokens.
- **Callback address**: The address to which the browser goes after the sign-in.
- **Token call**: One network request to the token address. It gets a new token or refreshes a token.
- **Sign-in**: The steps in which a user approves access in a browser.
- **Authorization code**: The short-lived code that the callback contains.
- **State value**: The value that connects one callback to one sign-in.
- **PKCE**: A protection that connects an authorization code to the application that started the sign-in.
- **Token cache**: The area in RAM that keeps the tokens of the current session or run.
- **Cache identifier**: An optional name in the configuration that separates tokens in the token cache.
- **Usable token**: A cached access token that did not expire.
- **Interactive grant type**: A grant type that needs a sign-in. Authorization Code is the only one in this feature.
- **Mask**: To show the fixed marker `[REDACTED]` in the place of a secret value.
- **Memory indicator**: The text in the status bar that shows the memory use.

"Feature 001" to "feature 005" are the specifications in the directories `specs/001-*` to `specs/005-*`.

### In Scope

- OAuth 2.0 configuration on requests, folders, and collections, with inheritance from the parent
- The grant types Authorization Code with optional PKCE, Client Credentials, and Password Credentials
- Automatic and manual token renewal with refresh tokens
- Client identifier, optional client secret, addresses, scope, state value, and extra parameters
- Selection of the place of the client credentials: authorization header or request body
- Selection of the place of the access token: header with a custom prefix, or query parameter
- Variables in the OAuth 2.0 fields, so that secrets stay outside the collection files
- Actions that get, refresh, show, and clear a token in the workspace
- Sign-in with the browser, with automatic capture of the callback
- Sign-in with a pasted callback address or code for remote terminal sessions
- Automatic token calls and token reuse in headless runs
- Masks for client secrets, passwords, tokens, and authorization codes in previews, logs, and reports
- A memory indicator in the bottom-right corner of the workspace
- Translations of all new texts

### Out of Scope

- The deprecated Implicit grant type
- The Device Authorization grant type and SAML bearer assertions
- Attachment of identity tokens to requests
- Storage of access tokens or refresh tokens on disk
- OAuth 1.0, Digest, AWS Signature, and NTLM authorization
- CPU graphs, full system monitors, and memory history charts
- GraphQL, gRPC, and WebSocket protocol support
- Request scripts and custom authentication plugins
- Telemetry and storage of credentials in cloud accounts

## Clarifications

### Session 2027-01-01

- Q: What does the workspace do when the callback address of Authorization Code is empty? → A: It uses the fixed default
  `http://127.0.0.1:8765/callback`. The editor shows this default, so that the user can register it.
- Q: In a workspace run, what happens to later requests after a failed or cancelled sign-in or token call? → A: The run
  does not try again with the same configuration. These requests fail with the same error. The other requests continue.
- Q: Are the values of extra parameters secrets? → A: The content decides. The application masks values from secret
  variables. A parameter with a credential name is a secret field. Other values stay visible.
- Q: What does the application do when a file selects the identity token as the token source? → A: It treats the option
  as unsupported. It sends no request and shows a translated error. A save keeps the option unchanged.
- Q: Does the application keep a usable token after a 401 response? → A: Yes. The workspace shows a translated hint to
  refresh or clear the token. A headless run continues with the same token.
- Q: What is the format and the position of the memory indicator? → A: It shows a whole number of megabytes. It is in
  the status bar, and the F1 help control is in the row directly above it.
- Q: What does a save do with a custom token prefix in a folder without a collection file? → A: The workspace does not
  save the file. It shows a translated error and keeps the edits.
- Q: What does the workspace show below 60 columns? → A: The resize message, and below it the F1 help control and the
  indicator. The help overlay also opens at this size.

## User Scenarios & Testing *(mandatory)*

The story numbers follow the user description. The priority shows the importance of each story.

### User Story 1 - Configure OAuth 2.0 and Fetch a Token in the Workspace (Priority: P1)

As a developer, I want to configure OAuth 2.0 fields and fetch a token so that I can test protected endpoints without
manual header copying.

**Why this priority**: All other OAuth 2.0 stories need the configuration, the token call, and the attached token.

**Independent Test**: Configure a request with Client Credentials against a local mock identity provider. Get a token,
send the request, and examine the request that the mock server receives.

**Acceptance Scenarios**:

1. **Given** a request with Client Credentials, **When** the user starts the action "Get Access Token", **Then** the
   workspace gets a token. It keeps the token in the token cache.
2. **Given** a usable token, **When** the user sends the request, **Then** the application attaches the token to the
   configured header or query parameter.
3. **Given** a client secret field that contains a variable, **When** the token call runs, **Then** the token address
   receives the resolved value. The editor continues to show the variable name.
4. **Given** an identity provider that rejects the client, **When** the user gets a token, **Then** the workspace shows
   a translated error with the reason. The token cache does not change.

---

### User Story 2 - Sign In With Authorization Code and PKCE Locally or Over SSH (Priority: P2)

As a developer, I want browser-based OAuth 2.0 sign-in with a remote fallback so that I can authenticate on both laptops
and remote servers.

**Why this priority**: Many identity providers permit only this grant type for users. But Story 1 already gives value
without a sign-in.

**Independent Test**: Use a local mock identity provider. Complete one sign-in with the automatic callback and one with
a pasted callback address. Then send a callback with a wrong state value.

**Acceptance Scenarios**:

1. **Given** a request with Authorization Code and PKCE on a local computer, **When** the user starts the sign-in,
   **Then** the browser opens. The workspace receives the authorization code automatically.
2. **Given** a remote terminal session without a local browser, **When** the user starts the sign-in, **Then** the
   workspace shows the sign-in address to copy. It accepts a pasted callback address or code.
3. **Given** a callback with a different state value, **When** the workspace receives it, **Then** it rejects the
   callback and shows a translated security error. It sends no token call.
4. **Given** an active sign-in, **When** the user cancels it, **Then** the workspace stops the wait and accepts no more
   callbacks.

---

### User Story 3 - Reuse and Refresh Tokens Automatically Across Requests (Priority: P2)

As an API tester, I want automatic token reuse and renewal so that multi-step workflows run smoothly without repeated
logins.

**Why this priority**: Users can work with manual token calls until this story is complete. The reuse removes repeated
work.

**Independent Test**: Put the configuration on a collection with three requests that inherit it. Send all requests and
count the token calls. Then let the token expire and send one request again.

**Acceptance Scenarios**:

1. **Given** a collection with OAuth 2.0, **When** its requests inherit the authorization, **Then** all these requests
   use the same cached access token.
2. **Given** an expired access token and a refresh token, **When** a request runs with automatic refresh, **Then** the
   application first refreshes the token. It then sends the request.
3. **Given** a user who cleared the cached token, **When** the next request runs, **Then** the application finds no
   token in the token cache.
4. **Given** a rejected refresh token, **When** a request with Client Credentials runs, **Then** the application gets a
   new token. It then sends the request.

---

### User Story 4 - Run OAuth 2.0 Collections Headlessly in Automated Tests (Priority: P2)

As a test engineer, I want automated runs to acquire OAuth 2.0 tokens without prompts so that end-to-end tests work in
pipelines.

**Why this priority**: Pipelines can use a token from a variable until this story is complete.

**Independent Test**: Run a collection without a terminal against a mock identity provider and a mock API. Use a private
certificate authority and a proxy. Examine the token calls, the requests, and the exit code.

**Acceptance Scenarios**:

1. **Given** a collection with Client Credentials or Password Credentials, **When** the run command starts, **Then** it
   gets a token automatically. It attaches the token to each request that inherits the configuration.
2. **Given** a run with custom certificates or proxy settings, **When** it makes a token call, **Then** the token call
   uses the same network settings.
3. **Given** a request that needs a sign-in, **When** the run command reaches it, **Then** the request fails immediately
   with a clear translated error. The run command does not wait for a user.
4. **Given** a failed token call, **When** the run ends, **Then** the report shows the error for each affected request.
   The exit code is 1.

---

### User Story 5 - Keep Secrets and Tokens Safe Everywhere (Priority: P1)

As a security reviewer, I want strict secret protection so that OAuth 2.0 credentials never leak into version control,
logs, or reports.

**Why this priority**: A leaked credential causes immediate harm. The protection must exist before users put real
credentials into the feature.

**Independent Test**: Use known test values for each secret and token. Save, send, and run with them. Then search all
files, logs, reports, and screens for these values.

**Acceptance Scenarios**:

1. **Given** a request with a cached access token, **When** the user saves the request, **Then** the file contains zero
   tokens and zero resolved secret values.
2. **Given** a token call or a request with a token, **When** the application writes logs or reports, **Then** it masks
   all secrets. This rule includes client secrets, access tokens, refresh tokens, and authorization codes.
3. **Given** an identity provider error with unsafe control characters, **When** the workspace shows the error, **Then**
   those characters do not change the screen layout.
4. **Given** a literal client secret in the editor, **When** the user saves the request, **Then** the workspace shows a
   translated error. The file does not receive the secret.

---

### User Story 6 - Monitor Live Memory Use in the Status Bar (Priority: P3)

As a user, I want to see the current memory use of the application in megabytes so that I can confirm the workspace
stays lightweight.

**Why this priority**: The indicator gives useful information, but no other function needs it. It is independent of
OAuth 2.0.

**Independent Test**: Open the workspace and compare the indicator with the value of the operating system. Load a large
response, and then make the window narrow.

**Acceptance Scenarios**:

1. **Given** an open workspace, **When** the user looks at the bottom-right corner, **Then** the status bar shows the
   memory use in megabytes. It is adjacent to the F1 help control.
2. **Given** active browsing and request runs, **When** the memory use changes, **Then** the indicator changes
   periodically. Keyboard input and mouse input have no delay.
3. **Given** a very narrow terminal window, **When** the workspace draws the status bar, **Then** the F1 help control
   stays visible and usable. The indicator becomes shorter or disappears fully.

---

### Edge Cases

Configuration:

- **Implicit grant type in a file**: The application does not send the request. A translated error names the grant type.
  A save keeps the configuration unchanged.
- **Identity token selected in a file**: The application does not send the request. A translated error names the option.
  A save keeps the option unchanged.
- **Necessary field empty or absent**: The application makes no network call. A translated error names the field.
- **Callback address empty**: The workspace uses the default callback address. This field is not a necessary field.
- **Extra parameter with a harmless name and a literal value**: The value stays visible, and a save writes it. An
  example is `audience`.
- **Variable without a value**: The application makes no network call. A translated error names the variable.
- **Request without authorization settings**: It sends no token. Only the explicit value `inherit` uses the parent
  configuration (feature 001).
- **No parent with authorization settings**: A request with `inherit` sends no token.
- **Header with the same name in the request**: The access token replaces the value of that header (feature 002).
- **Two parents with different configurations**: The nearest parent applies.

Token calls:

- **Response without an access token**: The application shows a translated error and keeps no token.
- **Response that is not valid or too large**: The application shows a translated error and keeps no token.
- **Response without an expiry time**: The application uses the token until the user clears it or the session ends.
- **Refresh response without a new refresh token**: The application keeps the old refresh token.
- **Token address that redirects**: The application does not follow the redirect. It shows a translated error.
- **Token address without encryption on a different computer**: The application shows a warning and makes the token
  call.
- **Target server rejects a usable token**: The user sees the real response. The application does not repeat the
  request and keeps the token. After a 401 response, the workspace also shows a hint.
- **Access token with control characters**: The application rejects the token and sends no request.
- **Computer clock that changes during the session**: The remaining time of a token stays correct.

Sign-in:

- **Callback port in use**: The workspace tells the user. The sign-in continues with the pasted callback.
- **Callback address on a different computer**: The workspace does not wait for an automatic callback. It asks for the
  pasted callback address or code.
- **Browser does not open**: The workspace shows the sign-in address to copy.
- **User denies the access**: The workspace shows the sanitized reason of the identity provider.
- **Sign-in page that the user closes**: The workspace waits until the time limit. The user can cancel before that.
- **Pasted code without a state value**: The workspace accepts it, because the user supplied it with an explicit action.
- **Sign-in that fails or that the user cancels during a run**: The run opens no second sign-in for the same
  configuration. Requests with other authorization settings continue. A new run or a manual action tries again.
- **Unrelated request to the callback port**: The workspace rejects it and continues to wait.

Session:

- **Different environment during a session**: The workspace deletes all cached tokens.
- **Exit during a token call or a sign-in**: The workspace stops the operation and closes the callback port.

Memory indicator:

- **Memory use not available from the operating system**: The workspace hides the indicator and shows no error.
- **Long status message**: The workspace cuts the message before it hides the indicator.
- **Active TLS warning in a narrow window**: The warning stays visible, and the indicator disappears first.

## Requirements *(mandatory)*

### Functional Requirements

FR-001 to FR-005 keep the numbers of the user description. The description ends in the list after FR-005. FR-006 and all
later requirements come from its scope, its stories, the constitution, and the rules of features 001 to 004.

#### OAuth 2.0 Configuration and Inheritance

- **FR-001**: Users MUST be able to configure OAuth 2.0 on requests, folders, and collections.
- **FR-002**: Requests and folders MUST be able to inherit the authorization settings of the nearest parent folder or
  collection.
- **FR-003**: The application MUST support these grant types:
  - Authorization Code
  - Client Credentials
  - Password Credentials
- **FR-004**: The application MUST support optional PKCE for Authorization Code. PKCE MUST be active unless the
  configuration turns it off.
- **FR-005**: The collection files MUST store these standard fields:
  - Grant type, authorization address, token address, and callback address
  - Client identifier and client secret reference
  - Scope and state value
  - Optional cache identifier
- **FR-006**: The collection files MUST also store these fields:
  - Optional refresh address and PKCE method
  - User name and password reference for Password Credentials
  - Place of the client credentials and place of the access token
  - Extra parameters
  - Automatic fetch and automatic refresh
- **FR-007**: Files with a configuration MUST be valid against the official OpenCollection schema.
- **FR-008**: The official schema has no field for the token prefix. The application MUST store a custom prefix in the
  extension area of the collection file, which the schema permits. If the folder has no collection file, a save with a
  custom prefix MUST NOT write a file. The workspace MUST show a translated error and MUST keep the edits.
- **FR-009**: The workspace MUST supply an editor for the authorization settings of a request, a folder, and a
  collection. Users MUST be able to operate it with the keyboard and with the mouse.
- **FR-010**: The editor MUST show only the fields that apply to the selected grant type.
- **FR-011**: The editor MUST show the name of the parent that supplies an inherited configuration.
- **FR-012**: Users MUST be able to use variables in each text field of the configuration.
- **FR-013**: Users MUST be able to add, change, and remove extra parameters for the sign-in, the token call, and the
  refresh. Each extra parameter of a token call or a refresh MUST have a place: header, query, or body. An extra
  parameter of a sign-in MUST have the place query, because a browser only opens an address.
- **FR-014**: An extra parameter MUST NOT replace a standard parameter of the protocol. The application MUST show a
  translated error for such a name.
- **FR-015**: For an unsupported value, the application MUST show a translated error that names the value. It MUST NOT
  send the request. A save MUST keep the value unchanged. These values are unsupported:
  - The Implicit grant type
  - The identity token as the token source (`source: id_token`)

#### Token Calls

- **FR-016**: Users MUST be able to send the client credentials in the authorization header or in the request body. The
  default MUST be the authorization header.
- **FR-017**: The application MUST accept a configuration without a client secret.
- **FR-018**: A token call MUST use the same certificates, proxy settings, TLS settings, and timeout as the request.
- **FR-019**: If a necessary field is empty or a variable has no value, the application MUST NOT make a network call.
  The translated error MUST name the field or the variable.
- **FR-020**: If the identity provider returns an error, the application MUST show its code and its sanitized
  description in a translated message.
- **FR-021**: A token call MUST NOT follow redirects.
- **FR-022**: The application MUST accept at most 1 MiB of response data from a token call. It MUST NOT write this data
  to disk.
- **FR-023**: The application MUST show a warning when a token address on a different computer has no encryption.
- **FR-024**: A token call MUST NOT count as a request in a report. Its time MUST NOT change the response time of the
  request.

#### Token Attachment

- **FR-025**: Users MUST be able to attach the access token to a header or to a query parameter. The default MUST be the
  `Authorization` header.
- **FR-026**: For a header, users MUST be able to set a custom prefix. The default MUST be `Bearer`. Users MUST also be
  able to use no prefix.
- **FR-027**: The application MUST attach the token to each request that uses the configuration directly or by
  inheritance.
- **FR-028**: After a redirect to a different server, the application MUST NOT send the access token. This rule applies
  to each header name and to the query parameter.
- **FR-029**: The application MUST reject an access token that contains control characters.

#### Token Cache and Renewal

- **FR-030**: The application MUST keep tokens only in RAM. It MUST NOT write a token to a file.
- **FR-031**: Requests with the same resolved configuration and the same cache identifier MUST share one token.
- **FR-032**: Requests with a different resolved configuration MUST NOT share a token. This rule applies also when the
  cache identifier is the same.
- **FR-033**: The application MUST treat a token as expired 10 seconds before its expiry time.
- **FR-034**: With automatic fetch, the application MUST get a token before a request that has no usable token.
  Automatic fetch MUST be active unless the configuration turns it off.
- **FR-035**: With automatic refresh, the application MUST refresh an expired token before the request. Automatic
  refresh MUST be active unless the configuration turns it off.
- **FR-036**: If a refresh fails, the application MUST delete the old token. It MUST then follow the rule of automatic
  fetch.
- **FR-080**: A 401 response MUST NOT delete a cached token and MUST NOT cause a token call. The workspace MUST show a
  translated hint that the user can refresh or clear the token.
- **FR-037**: Without a usable token and without automatic fetch, the workspace MUST NOT send the request. The
  translated error MUST tell the user how to get a token.
- **FR-038**: If a refresh response contains a new refresh token, the application MUST replace the old one.
- **FR-039**: The workspace MUST delete all tokens when the user changes the environment, opens a different collection,
  or quits.

#### Token Actions in the Workspace

- **FR-040**: Users MUST be able to get, refresh, show, and clear the token of a configuration with explicit actions.
- **FR-041**: The token view MUST show the state of the token, the remaining time, the scope, and the presence of a
  refresh token. It MUST mask the token values.
- **FR-042**: Users MUST be able to show a masked token temporarily and to copy it. The rules of feature 004 for masked
  values MUST apply.
- **FR-043**: After a clear action, the application MUST NOT use the old access token or the old refresh token.
- **FR-044**: The workspace MUST accept input during a token call or a sign-in. Users MUST be able to cancel both.
- **FR-045**: The workspace MUST NOT make a token call or open a browser without a user action. A send action and a run
  action permit both.

#### Sign-In

- **FR-046**: The workspace MUST open the sign-in address in the default browser when a local browser is available.
- **FR-047**: The workspace MUST always show the sign-in address and let the user copy it. On the screen, the workspace
  MUST mask only the secrets of FR-064 in this address. The copy MUST contain the full address without a mask. The copy
  MUST also work in a remote terminal session.
- **FR-048**: The workspace MUST open only sign-in addresses that start with `http://` or `https://`.
- **FR-049**: The workspace MUST receive the callback automatically when the callback address is on the same computer.
  Other computers MUST NOT have access to the callback port. If the callback address is empty, the workspace MUST use
  `http://127.0.0.1:8765/callback`. The editor MUST show this default.
- **FR-050**: During each sign-in, users MUST be able to paste a callback address or an authorization code.
- **FR-051**: Each sign-in MUST use a new random state value, unless the configuration contains a state value.
- **FR-052**: The workspace MUST reject a received or pasted callback address with a missing or different state value.
  It MUST show a translated security error and MUST NOT make a token call.
- **FR-053**: With PKCE, each sign-in MUST use a new random secret. The default method MUST be `S256`.
- **FR-054**: The workspace MUST close the callback port after the sign-in ends, after a cancel, and after the time
  limit. The time limit MUST be 5 minutes.
- **FR-055**: After a callback, the browser MUST show a translated page that tells the user to go back to the terminal.
  The page MUST NOT contain a token or an authorization code.
- **FR-056**: The workspace MUST permit only one active sign-in.

#### Headless Runs

- **FR-057**: The run command MUST get tokens automatically for Client Credentials and Password Credentials. It MUST do
  this also when the configuration turns automatic fetch off.
- **FR-058**: The run command MUST reuse a usable token for all requests of one run.
- **FR-059**: The run command MUST NOT open a browser, open a callback port, or ask a question.
- **FR-060**: If a request needs a sign-in, the run command MUST record a translated error for it. The error MUST name
  the grant type. The run command MUST NOT send this request.
- **FR-061**: After a failed token call, the run command MUST NOT repeat it with the same configuration in the same run.
  Each later request with that configuration MUST fail with the same error. Folder runs and collection runs in the
  workspace MUST follow the same rule. There, the rule also applies to a failed or cancelled sign-in.
- **FR-062**: A failed token call MUST cause exit code 1. The stop-on-failure option MUST apply to it.
- **FR-063**: The headless preset MUST contain all functions of this section.

#### Secret Protection

- **FR-064**: The application MUST mask these values in previews, logs, error messages, and reports:
  - Client secrets and passwords
  - Access tokens and refresh tokens
  - Authorization codes and PKCE secrets
  - Extra parameters that are secret fields or that get their value from a secret variable
- **FR-065**: The mask MUST also cover the encoded forms of these values. An example is the base64 text of the client
  credentials.
- **FR-066**: The mask MUST also cover an access token in a query parameter of a request address.
- **FR-067**: A save MUST NOT write an access token, a refresh token, an authorization code, or a resolved secret value
  to a collection file.
- **FR-068**: The client secret and the password MUST be secret fields. The rules of feature 004 for literal secrets
  MUST apply to them on requests, folders, and collections. An extra parameter MUST also be a secret field in each of
  these conditions:
  - Its name is `client_assertion`.
  - Its name contains `secret`, `password`, `token`, or `key`. The comparison MUST ignore upper case and lower case.
- **FR-069**: The application MUST neutralize unsafe control characters in all text from an identity provider before it
  shows or records the text.
- **FR-070**: Logs MUST NOT contain the content of a token call or its response.

#### Memory Indicator

- **FR-071**: The status bar MUST show the current memory use of the application as a whole number of megabytes.
- **FR-072**: The indicator MUST be at the right end of the status bar. The F1 help control is at the right end of the
  row directly above it.
- **FR-073**: The workspace MUST measure the memory use every 2 seconds.
- **FR-074**: A measurement MUST cause a new draw only when the visible number changes.
- **FR-075**: The measurement MUST NOT delay keyboard input, mouse input, or a run.
- **FR-076**: In a narrow window, the indicator MUST first become shorter and then disappear. It MUST NOT show an
  incomplete number.
- **FR-077**: The F1 help control and the TLS warning MUST have priority over the indicator.
- **FR-081**: Below 60 columns or 16 rows, the workspace MUST show the F1 help control and the indicator below the
  resize message. This rule needs a window with 3 or more rows. The help overlay MUST also open at this size.
- **FR-078**: If the operating system gives no value, the workspace MUST hide the indicator.

#### Translations

- **FR-079**: All new labels, prompts, status messages, errors, and the text of the indicator MUST come from the
  translation system. Each text MUST exist in English, Brazilian Portuguese, and Spanish.

### Key Entities

- **OAuth 2.0 configuration**: The grant type, addresses, client identifier, secret references, scope, and options. It
  belongs to one request, folder, or collection.
- **Cached token**: An access token with its expiry time, its scope, and an optional refresh token. It exists only in
  RAM and belongs to one resolved configuration.
- **Token cache**: The set of cached tokens of one workspace session or one headless run.
- **Sign-in attempt**: One active sign-in with its state value, its PKCE secret, its callback address, and its time
  limit.
- **Extra parameter**: A name, a value, and a place. It belongs to the sign-in, the token call, or the refresh.
- **Memory reading**: The most recent memory use of the application in megabytes.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: A user with the client data available configures Client Credentials and sends a request with a token in
  less than 2 minutes.
- **SC-002**: Tests complete each of the three grant types without a manual copy of a token into a header.
- **SC-003**: A sign-in works in 100 percent of the test cases with the automatic callback and with the pasted callback.
- **SC-004**: 100 percent of the callbacks with a wrong or missing state value cause an error and zero token calls.
- **SC-005**: A run of 100 requests that inherit one configuration makes exactly one token call while the token is
  usable.
- **SC-006**: With an expired token and a valid refresh token, 100 percent of the test requests succeed without a user
  action.
- **SC-007**: A headless request that needs a sign-in fails in less than 1 second. The error names the cause.
- **SC-008**: A search for known test secrets and tokens finds zero matches in collection files, logs, reports, cache
  files, temporary files, and default screens.
- **SC-009**: Tests with hostile text from an identity provider find zero control characters on the screen.
- **SC-010**: The workspace shows the effect of a key or a click in less than 100 milliseconds. This limit also applies
  during a token call, a sign-in, and a memory measurement.
- **SC-011**: The indicator shows a change of the memory use in less than 3 seconds. Its value differs by at most 5
  percent from the value of the operating system.
- **SC-012**: In each window width from 20 to 200 columns, the F1 help control is visible and usable. The indicator is
  complete or absent.
- **SC-013**: While the visible number stays the same, the indicator causes zero screen draws.
- **SC-014**: All tests of features 001 to 005 continue to pass. Only these tests can change:
  - The tests that expect an error for OAuth 2.0
  - The tests that contain the exact list of dependencies
  - The test that expects only the resize message in a small window
  - The test that contains the exact list of secret fields
  - The tests that need a new field or a new parameter to compile. Their expected results MUST stay the same.

## Assumptions

Configuration:

- Only the explicit value `inherit` uses a parent configuration. This rule of feature 001 stays unchanged.
- Other tools ignore the custom prefix in the extension area. They use their own default prefix for the same collection.
- The cache identifier separates tokens of configurations that are otherwise identical. An example is two users of one
  client.
- Identity providers ignore unknown parameters, as the OAuth 2.0 standard requires. PKCE can thus be active by default.
- Without a refresh address, the application uses the token address for the refresh.

Tokens:

- A user signs in again after each start of the workspace, because tokens never go to disk.
- A headless run starts with an empty token cache. Authorization Code thus always fails in a headless run.
- A pipeline that has a token from a different source can use bearer authorization with a variable.
- The application attaches only access tokens. It does not attach identity tokens.
- The application does not verify or decode the content of a token.

Security:

- A pasted code without an address has no state value. The workspace cannot verify its source. PKCE gives protection in
  this case.
- The sign-in address contains the client identifier and the state value. The workspace must show it, so that the user
  can copy it.
- The secret variables and the permitted environment variables follow the rules of features 001 and 003.

Memory indicator:

- The memory use is the physical memory that the operating system reports for the application process. It does not
  include other programs, such as the text editor or Git.
- One megabyte is 1,048,576 bytes, as in most system monitors.
- The F1 help control is in the key row above the status bar since feature 004. This feature does not move it. The two
  controls are thus adjacent in the bottom-right corner.

Dependencies on the existing features:

- Feature 001 supplies the inheritance, the variables, and the masks. Feature 002 supplies the network settings.
- Feature 002 rejects OAuth 2.0 with an error at this time. This feature replaces that rule.
- The workspace of feature 004 has no editor for folder settings or collection settings. FR-009 needs this addition.
- Feature 004 limits screen draws to events and state changes. A change of the visible number is a state change.
