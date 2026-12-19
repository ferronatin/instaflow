# Instagram Login compatibility

All rows use Instagram Login. Basic means instagram_business_basic. Comments adds instagram_business_manage_comments. Messages adds instagram_business_manage_messages. Request all three for the example.

| Operation | Official resource | Scope | Implementation and limits |
|---|---|---|---|
| Profile | [GET /{user}](https://developers.facebook.com/documentation/instagram-platform/instagram-graph-api/reference/ig-user) | Basic | Selected fields |
| Posts | [GET /{user}/media](https://developers.facebook.com/documentation/instagram-platform/instagram-graph-api/reference/ig-user/media) | Basic | Cursor reads |
| Comments | [GET /{media}/comments and GET or POST /{comment}/replies](https://developers.facebook.com/documentation/instagram-platform/comment-moderation) | Comments | List and public reply |
| Private reply | [POST /{user}/messages](https://developers.facebook.com/documentation/instagram-platform/private-replies) | Comments and Messages for the flow | One per comment within seven days. Live excluded |
| Direct | [POST /{user}/messages](https://developers.facebook.com/documentation/business-messaging/instagram-messaging) | Messages | Text after inbound response, standard 24-hour window |
| Login | [Authorize and exchange](https://developers.facebook.com/documentation/instagram-platform/instagram-api-with-instagram-login/business-login) | Requested scopes | Server-side, callback supplied by host |
| Token renewal | [GET /refresh_access_token](https://developers.facebook.com/documentation/instagram-platform/reference/refresh_access_token) | Valid long-lived token | At least 24 hours old and unexpired |

No live account calls were used for validation. Access depends on app review, account role and API version.
